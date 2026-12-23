pub mod data;
pub mod input;
pub mod koma_header;
pub mod palette;
pub mod profile;
pub mod runtime {
    #[path = "file_lock.rs"]
    pub(crate) mod file_lock;
    #[path = "ipc_server.rs"]
    pub mod ipc_server;
}
pub mod web_bridge;
pub mod workspace;
