//! Background IPC server receiving CLI and MCP requests.

use std::io::ErrorKind;
#[cfg(not(unix))]
use std::net::{SocketAddr, TcpStream as IpcStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream as IpcStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

use koma_ipc::protocol::{IpcRequest, IpcResponse};
#[cfg(not(unix))]
use mio::net::TcpListener as IpcListener;
#[cfg(unix)]
use mio::net::UnixListener as IpcListener;
use mio::{Events, Interest, Poll, Token, Waker};

const LISTENER: Token = Token(0);
const SHUTDOWN: Token = Token(1);

pub struct PendingIpc {
    pub req: IpcRequest,
    pub reply: mpsc::SyncSender<IpcResponse>,
}

pub struct IpcServer {
    rx: mpsc::Receiver<PendingIpc>,
    socket_path: String,
    stop: Arc<AtomicBool>,
    shutdown_waker: Waker,
    accept_thread: Option<JoinHandle<()>>,
    _endpoint_lock: Option<std::fs::File>,
    private_marker: Option<PathBuf>,
}

impl IpcServer {
    pub fn start_headless(socket_path: String, shared_endpoint: bool) -> Result<Self, String> {
        Self::start_with_wake(socket_path, shared_endpoint, Arc::new(|| {}))
    }

    pub fn start_with_wake(
        socket_path: String,
        shared_endpoint: bool,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let endpoint_lock = if shared_endpoint {
            let lock_path = format!("{socket_path}.lock");
            Some(
                super::file_lock::try_lock(Path::new(&lock_path))?
                    .ok_or_else(|| format!("IPC endpoint already in use: {socket_path}"))?,
            )
        } else {
            None
        };
        let mut poll = Poll::new().map_err(|e| format!("Failed to initialize IPC polling: {e}"))?;
        let shutdown_waker = Waker::new(poll.registry(), SHUTDOWN)
            .map_err(|e| format!("Failed to initialize IPC wakeup: {e}"))?;

        #[cfg(unix)]
        let mut listener = {
            let _ = std::fs::remove_file(&socket_path);
            IpcListener::bind(&socket_path)
                .map_err(|e| format!("Failed to bind IPC socket {socket_path}: {e}"))?
        };

        #[cfg(not(unix))]
        let mut listener = IpcListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .map_err(|e| format!("Failed to bind IPC TCP listener: {e}"))?;

        let (tx, rx) = mpsc::channel::<PendingIpc>();
        let mut server = Self {
            rx,
            socket_path,
            stop: Arc::new(AtomicBool::new(false)),
            shutdown_waker,
            accept_thread: None,
            _endpoint_lock: endpoint_lock,
            private_marker: None,
        };
        poll.registry()
            .register(&mut listener, LISTENER, Interest::READABLE)
            .map_err(|e| format!("Failed to register IPC listener: {e}"))?;

        #[cfg(not(unix))]
        {
            let port = listener
                .local_addr()
                .map_err(|e| format!("Failed to inspect IPC TCP port: {e}"))?
                .port();
            std::fs::write(&server.socket_path, port.to_string()).map_err(|e| {
                format!("Failed to write IPC port file {}: {e}", server.socket_path)
            })?;
        }

        let stop_flag = Arc::clone(&server.stop);
        let accept_thread = std::thread::Builder::new()
            .name("koma-ipc-server".into())
            .spawn(move || {
                let mut events = Events::with_capacity(2);
                while !stop_flag.load(Ordering::Relaxed) {
                    match poll.poll(&mut events, None) {
                        Ok(()) => {}
                        Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                    if events.iter().any(|event| event.token() == SHUTDOWN) {
                        break;
                    }
                    while !stop_flag.load(Ordering::Relaxed) {
                        let stream: IpcStream = match listener.accept() {
                            Ok((stream, _)) => stream.into(),
                            Err(err) => match err.kind() {
                                ErrorKind::WouldBlock => break,
                                ErrorKind::Interrupted | ErrorKind::ConnectionAborted => continue,
                                _ => return,
                            },
                        };
                        let tx = tx.clone();
                        let wake = Arc::clone(&wake);
                        std::thread::spawn(move || {
                            // Client workers use blocking I/O with timeouts.
                            if stream.set_nonblocking(false).is_err() {
                                return;
                            }
                            let timeout = Duration::from_secs(10);
                            let _ = stream.set_read_timeout(Some(timeout));
                            let _ = stream.set_write_timeout(Some(timeout));
                            if let Ok(cloned) = stream.try_clone() {
                                handle_client(cloned, stream, &tx, &*wake);
                            }
                        });
                    }
                }
            })
            .map_err(|e| format!("Failed to spawn IPC accept thread: {e}"))?;

        server.accept_thread = Some(accept_thread);
        Ok(server)
    }

    pub fn publish_private_endpoint(&mut self, id: &str) -> Result<(), String> {
        let root = koma_ipc::workspaces::state_root()?;
        self.publish_private_endpoint_in(&root, id)
    }

    pub fn publish_private_endpoint_in(&mut self, root: &Path, id: &str) -> Result<(), String> {
        use koma_ipc::workspaces::PRIVATE_ENDPOINTS;

        let dir = root.join(PRIVATE_ENDPOINTS);
        let marker = dir.join(id);
        let temp = marker.with_extension("tmp");
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&temp, &self.socket_path))
            .and_then(|()| std::fs::rename(&temp, &marker))
            .map_err(|err| format!("Could not publish {}: {err}", marker.display()))?;
        self.private_marker = Some(marker);
        Ok(())
    }

    pub fn try_recv(&self) -> Option<PendingIpc> {
        self.rx.try_recv().ok()
    }
}

fn handle_client<R: std::io::Read, W: std::io::Write>(
    reader: R,
    mut writer: W,
    tx: &mpsc::Sender<PendingIpc>,
    wake: &dyn Fn(),
) {
    use std::io::{BufRead, BufReader};

    let mut line = String::new();
    let resp = match BufReader::new(reader).read_line(&mut line) {
        Ok(0) => return,
        Ok(_) => match serde_json::from_str::<IpcRequest>(line.trim()) {
            Ok(req) => {
                let (reply_tx, reply_rx) = mpsc::sync_channel(1);
                if tx
                    .send(PendingIpc {
                        req,
                        reply: reply_tx,
                    })
                    .is_err()
                {
                    IpcResponse::err("App IPC channel closed")
                } else {
                    wake();
                    reply_rx
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap_or_else(|_| IpcResponse::err("IPC request timed out"))
                }
            }
            Err(e) => IpcResponse::err(format!("Invalid IPC request JSON: {e}")),
        },
        Err(e) => IpcResponse::err(format!("IPC read error: {e}")),
    };

    let out = format!(
        "{}\n",
        serde_json::to_string(&resp).unwrap_or_else(|_| r#"{"Err":"serialize failed"}"#.into())
    );
    let _ = writer.write_all(out.as_bytes());
    let _ = writer.flush();
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        if let Some(thread) = self.accept_thread.take() {
            self.stop.store(true, Ordering::Relaxed);
            if self.shutdown_waker.wake().is_ok() {
                let _ = thread.join();
            }
        }
        if let Some(marker) = &self.private_marker {
            let _ = std::fs::remove_file(marker);
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use koma_ipc::protocol::{IpcCommand, IpcPayload, WebCommand, WebReadArgs, WebReadData};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::Shutdown;
    use std::time::Instant;

    fn test_socket(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("koma-ipc-{name}-{}.sock", std::process::id()))
    }

    fn connect(socket: &Path) -> IpcStream {
        #[cfg(unix)]
        let client = IpcStream::connect(socket).unwrap();
        #[cfg(not(unix))]
        let client = {
            let port: u16 = std::fs::read_to_string(socket).unwrap().parse().unwrap();
            IpcStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).unwrap()
        };
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client
    }

    #[test]
    fn ipc_drop_stops_idle_listener() {
        let socket = test_socket("drop");
        let server = IpcServer::start_headless(socket.to_str().unwrap().to_owned(), false).unwrap();
        let mut client = connect(&socket);
        client.shutdown(Shutdown::Write).unwrap();
        assert_eq!(client.read(&mut [0]).unwrap(), 0);

        let stop = Arc::clone(&server.stop);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            drop(server);
            tx.send(Arc::strong_count(&stop)).unwrap();
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), 1);
        assert!(!socket.exists());
    }

    #[test]
    fn ipc_sends_complete_large_web_read() {
        let socket = test_socket("large");
        let server = IpcServer::start_headless(socket.to_str().unwrap().to_owned(), false).unwrap();
        let mut client = connect(&socket);

        let request = IpcRequest::new(IpcCommand::Web(WebCommand::Read(WebReadArgs {
            koma_id: Some("web-1".into()),
            within: None,
        })));
        writeln!(client, "{}", serde_json::to_string(&request).unwrap()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let pending = loop {
            if let Some(pending) = server.try_recv() {
                break pending;
            }
            assert!(Instant::now() < deadline, "IPC request did not arrive");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(pending.req, request);

        let response = IpcResponse::Ok(IpcPayload::WebRead(WebReadData {
            koma_id: "web-1".into(),
            markdown: Some("Markdown と改行\n".repeat(64 * 1024)),
            title: None,
            url: None,
        }));
        let expected = format!("{}\n", serde_json::to_string(&response).unwrap());
        pending.reply.send(response).unwrap();
        let mut actual = String::new();
        BufReader::new(client).read_line(&mut actual).unwrap();
        assert_eq!(actual.len(), expected.len());
        assert!(actual == expected, "IPC response changed");
    }
}
