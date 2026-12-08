use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::STANDARD, Engine};
use koma_core::model::KomaId;
use koma_ipc::protocol::IpcPayload;
use makepad_widgets::*;
use makepad_zune_png::{
    makepad_zune_core::{bit_depth::BitDepth, colorspace::ColorSpace, options::EncoderOptions},
    PngEncoder,
};

use crate::app::ipc_dispatch::{send_result, IpcReply};
use crate::app::App;
use crate::runtime::platform;

#[derive(Debug)]
pub(in crate::app) struct ScreenshotReadyForSave {
    pub(in crate::app) filename: String,
    pub(in crate::app) png: Vec<u8>,
}

#[derive(Debug)]
pub(in crate::app) struct ScreenshotToast(pub(in crate::app) String);

pub(in crate::app) enum TerminalScreenshotOutput {
    File(Option<String>),
    Inline,
}

impl App {
    pub(in crate::app) fn capture_focused_koma_screenshot(
        &mut self,
        cx: &mut Cx,
        to_clipboard: bool,
    ) {
        let Some(koma) = self.state.current_sheet().focused_koma() else {
            self.show_toast(cx, "No focused Koma");
            return;
        };
        let koma_id = koma.id.clone();
        let label = koma.label.clone();
        let queued = self.with_strip_mut(cx, |strip, cx| {
            strip.queue_koma_capture(
                cx,
                koma_id,
                Box::new(move |result| {
                    std::thread::spawn(move || match result {
                        Ok((w, h, rgba)) if to_clipboard => {
                            let msg = match platform::copy_rgba_to_clipboard(
                                w as usize, h as usize, rgba,
                            ) {
                                Ok(()) => "Copied screenshot to clipboard".into(),
                                Err(err) => err,
                            };
                            Cx::post_action(ScreenshotToast(msg));
                        }
                        Ok((w, h, rgba)) => match encode_png_rgba(w, h, &rgba) {
                            Ok(png) => Cx::post_action(ScreenshotReadyForSave {
                                filename: suggested_screenshot_filename(&label),
                                png,
                            }),
                            Err(err) => Cx::post_action(ScreenshotToast(err)),
                        },
                        Err(err) => Cx::post_action(ScreenshotToast(err)),
                    });
                }),
            )
        });
        match queued {
            Some(Ok(())) => cx.redraw_all(),
            Some(Err(err)) => self.show_toast(cx, err),
            None => self.show_toast(cx, "Sheet Strip unavailable"),
        }
    }

    pub(in crate::app) fn handle_screenshot_file_dialog(
        &mut self,
        cx: &mut Cx,
        action: &makepad_widgets::makepad_platform::file_dialogs::FileDialogAction,
    ) -> bool {
        use makepad_widgets::makepad_platform::file_dialogs::FileDialogAction;
        match action {
            FileDialogAction::SaveFileSelected { id, path }
                if *id == live_id!(koma_screenshot_save) =>
            {
                let Some(png) = self.pending_screenshot_save.take() else {
                    return true;
                };
                match std::fs::write(path, &png) {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        self.show_toast(cx, format!("Saved {name}"));
                    }
                    Err(err) => self.show_toast(
                        cx,
                        format!("Failed to write screenshot to {}: {err}", path.display()),
                    ),
                }
                true
            }
            FileDialogAction::SaveFileCancelled { id } if *id == live_id!(koma_screenshot_save) => {
                self.pending_screenshot_save = None;
                true
            }
            _ => false,
        }
    }

    pub(in crate::app) fn dispatch_terminal_screenshot(
        &mut self,
        cx: &mut Cx,
        koma_id: Option<String>,
        output: TerminalScreenshotOutput,
        caller: Option<&KomaId>,
        reply: IpcReply,
    ) {
        let koma_id = match self
            .state
            .resolve_terminal(koma_id.map(KomaId::from).as_ref(), caller)
        {
            Ok(koma) => koma.id.clone(),
            Err(err) => return send_result(reply, Err(err)),
        };
        let dest = match output {
            TerminalScreenshotOutput::Inline => None,
            TerminalScreenshotOutput::File(Some(path)) => Some(PathBuf::from(path)),
            TerminalScreenshotOutput::File(None) => {
                let ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                Some(std::env::temp_dir().join(format!("koma-{koma_id}-{ms}.png")))
            }
        };
        let koma_id_str = koma_id.clone().into_string();
        let reply_slot = std::sync::Arc::new(std::sync::Mutex::new(Some(reply)));
        let reply_cb = std::sync::Arc::clone(&reply_slot);
        let queued = self.with_strip_mut(cx, |strip, cx| {
            strip.queue_koma_capture(
                cx,
                koma_id,
                Box::new(move |result| {
                    let Some(reply) = reply_cb
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .take()
                    else {
                        return;
                    };
                    std::thread::spawn(move || {
                        let res = result.and_then(|(w, h, rgba)| {
                            let png = encode_png_rgba(w, h, &rgba)?;
                            if let Some(dest) = dest {
                                write_png_file(&dest, &png)?;
                                Ok(IpcPayload::TerminalScreenshot {
                                    koma_id: koma_id_str,
                                    path: dest.to_string_lossy().into_owned(),
                                })
                            } else {
                                Ok(IpcPayload::TerminalScreenshotPng {
                                    base64: STANDARD.encode(png),
                                })
                            }
                        });
                        send_result(reply, res);
                    });
                }),
            )
        });
        match queued {
            Some(Ok(())) => cx.redraw_all(),
            Some(Err(err)) => {
                if let Some(reply) = reply_slot
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
                {
                    send_result(reply, Err(err));
                }
            }
            None => {
                if let Some(reply) = reply_slot
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take()
                {
                    send_result(reply, Err("Sheet Strip unavailable".into()));
                }
            }
        }
    }
}

fn suggested_screenshot_filename(label: &str) -> String {
    let slug: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(40)
        .collect();
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if slug.is_empty() {
        format!("koma-screenshot-{secs}.png")
    } else {
        format!("koma-{slug}-{secs}.png")
    }
}

fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let options = EncoderOptions::default()
        .set_width(width as usize)
        .set_height(height as usize)
        .set_depth(BitDepth::Eight)
        .set_colorspace(ColorSpace::RGBA);
    let mut png = Vec::new();
    PngEncoder::new(rgba, options)
        .encode(&mut png)
        .map_err(|e| format!("Failed to encode PNG: {e:?}"))?;
    Ok(png)
}

fn write_png_file(dest: &Path, png: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    std::fs::write(dest, png)
        .map_err(|e| format!("Failed to write screenshot to {}: {e}", dest.display()))
}
