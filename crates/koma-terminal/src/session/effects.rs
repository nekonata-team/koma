use crate::{
    KomaTermAction, TermProgramStatusEvent, TermProgramStatusKind, TermProgramStatusState,
};
use libghostty_vt::effect::{
    self, ClipboardLocation, ClipboardWriteError, ConformanceLevel, DeviceAttributeFeature,
    DeviceAttributes, DeviceType, PrimaryDeviceAttributes,
    ProgramStatusKind as VtProgramStatusKind, ProgramStatusState as VtProgramStatusState,
    SecondaryDeviceAttributes, SemanticPromptKind, TertiaryDeviceAttributes,
};
use libghostty_vt::report::SizeReportSize;
use libghostty_vt::Terminal;

type Reply = Box<dyn Fn(&[u8])>;

pub(super) struct SessionEffects {
    pub actions: Vec<KomaTermAction>,
    pub size: SizeReportSize,
    reply: Reply,
}

impl SessionEffects {
    pub fn get_mut<'t>(terminal: &'t mut Terminal<'_>) -> Result<&'t mut Self, String> {
        terminal
            .effect_handler_mut::<Self>()
            .map_err(|e| format!("get terminal effects: {e}"))
    }

    pub fn register(
        terminal: &mut Terminal<'_>,
        size: SizeReportSize,
        reply: impl Fn(&[u8]) + 'static,
    ) -> libghostty_vt::error::Result<()> {
        // A read callback also enables Kitty paste events. Leave it unset until
        // clipboard reads have a policy so user-initiated paste still sends text.
        terminal
            .register_effects(Self {
                actions: Vec::new(),
                size,
                reply: Box::new(reply),
            })?
            .with_on_pty_write()?
            .with_on_bell()?
            .with_on_title_changed()?
            .with_on_pwd_changed()?
            .with_on_desktop_notification()?
            .with_on_program_status()?
            .with_on_semantic_prompt()?
            .with_on_size()?
            .with_on_device_attributes()?
            .with_on_clipboard_write()?;
        Ok(())
    }
}

impl effect::OnPtyWrite for SessionEffects {
    fn on_pty_write(&mut self, _: &Terminal<'_>, data: &[u8]) {
        (self.reply)(data);
    }
}

impl effect::OnBell for SessionEffects {
    fn on_bell(&mut self, _: &Terminal<'_>) {
        self.actions.push(KomaTermAction::Bell);
    }
}

impl effect::OnTitleChanged for SessionEffects {
    fn on_title_changed(&mut self, term: &Terminal<'_>) {
        if let Ok(title) = term.title() {
            self.actions.push(KomaTermAction::TitleChanged(
                String::from_utf8_lossy(title).into_owned(),
            ));
        }
    }
}

impl effect::OnPwdChanged for SessionEffects {
    fn on_pwd_changed(&mut self, term: &Terminal<'_>) {
        if let Ok(pwd) = term.pwd() {
            let decoded = decode_osc7_pwd(&String::from_utf8_lossy(pwd));
            if !decoded.is_empty() {
                self.actions.push(KomaTermAction::PwdChanged(decoded));
            }
        }
    }
}

impl effect::OnDesktopNotification for SessionEffects {
    fn on_desktop_notification(
        &mut self,
        _: &Terminal<'_>,
        notif: effect::DesktopNotification<'_>,
    ) {
        let title = String::from_utf8_lossy(notif.title()).into_owned();
        let body = String::from_utf8_lossy(notif.body()).into_owned();
        self.actions
            .push(KomaTermAction::Notification { title, body });
    }
}

impl effect::OnProgramStatus for SessionEffects {
    fn on_program_status(&mut self, _: &Terminal<'_>, report: effect::ProgramStatus<'_>) {
        let Ok(state) = report.state() else {
            return;
        };
        let state = match state {
            VtProgramStatusState::Idle => TermProgramStatusState::Idle,
            VtProgramStatusState::Working => TermProgramStatusState::Working,
            VtProgramStatusState::Blocked => TermProgramStatusState::Blocked,
            VtProgramStatusState::Done => TermProgramStatusState::Done,
            VtProgramStatusState::Error => TermProgramStatusState::Error,
            VtProgramStatusState::Clear => TermProgramStatusState::Clear,
            _ => return,
        };
        let kind = match report.kind().unwrap_or(VtProgramStatusKind::None) {
            VtProgramStatusKind::Permission => TermProgramStatusKind::Permission,
            VtProgramStatusKind::Question => TermProgramStatusKind::Question,
            VtProgramStatusKind::Auth => TermProgramStatusKind::Auth,
            _ => TermProgramStatusKind::None,
        };
        self.actions
            .push(KomaTermAction::ProgramStatus(TermProgramStatusEvent {
                state,
                kind,
                progress: report.progress(),
                id: String::from_utf8_lossy(report.id()).into_owned(),
                app: String::from_utf8_lossy(report.app()).into_owned(),
                title: String::from_utf8_lossy(report.title()).into_owned(),
                message: String::from_utf8_lossy(report.message()).into_owned(),
            }));
    }
}

impl effect::OnSemanticPrompt for SessionEffects {
    fn on_semantic_prompt(&mut self, _: &Terminal<'_>, event: effect::SemanticPrompt<'_>) {
        if matches!(event.kind(), Ok(SemanticPromptKind::PromptStart)) {
            self.actions.push(KomaTermAction::PromptStarted);
        }
    }
}

impl effect::OnSize for SessionEffects {
    fn on_size(&mut self, _: &Terminal<'_>) -> Option<SizeReportSize> {
        Some(self.size)
    }
}

impl effect::OnDeviceAttributes for SessionEffects {
    fn on_device_attributes(&mut self, _: &Terminal<'_>) -> Option<DeviceAttributes> {
        const FEATURES: [DeviceAttributeFeature; 2] = [
            DeviceAttributeFeature::ANSI_COLOR,
            DeviceAttributeFeature::CLIPBOARD,
        ];
        Some(DeviceAttributes {
            primary: PrimaryDeviceAttributes::new(ConformanceLevel::VT220, &FEATURES),
            secondary: SecondaryDeviceAttributes {
                device_type: DeviceType::VT220,
                firmware_version: 10,
                rom_cartridge: 0,
            },
            tertiary: TertiaryDeviceAttributes::default(),
        })
    }
}

impl effect::OnClipboardWrite for SessionEffects {
    fn on_clipboard_write(
        &mut self,
        _: &Terminal<'_>,
        write: effect::ClipboardWrite<'_>,
    ) -> effect::Replied {
        let contents = write.contents().collect::<Vec<_>>();
        let text = match contents.iter().find(|content| {
            content.mime == b"text/plain" || content.mime.starts_with(b"text/plain;")
        }) {
            Some(content) => String::from_utf8(content.data.to_vec()).ok(),
            None if contents.is_empty() => Some(String::new()),
            None => None,
        };
        drop(contents);
        if write.location() == ClipboardLocation::Standard {
            if let Some(text) = text {
                self.actions.push(KomaTermAction::ClipboardWrite(text));
                return write.reply(Ok(())).finish();
            }
        }
        write.reply(Err(ClipboardWriteError::Unsupported)).finish()
    }
}

fn decode_osc7_pwd(raw: &str) -> String {
    let path = if let Some(rest) = raw.strip_prefix("file://") {
        rest.find('/').map(|i| &rest[i..]).unwrap_or(rest)
    } else {
        raw
    };
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;
    use std::rc::Rc;

    fn test_terminal() -> (Terminal<'static>, Rc<RefCell<Vec<u8>>>) {
        let mut terminal = Terminal::new(80, 24).unwrap();
        let replies = Rc::new(RefCell::new(Vec::new()));
        let writer = Rc::clone(&replies);
        let size = SizeReportSize {
            rows: 24,
            columns: 80,
            cell_width: 16,
            cell_height: 32,
        };
        SessionEffects::register(&mut terminal, size, move |bytes| {
            writer.borrow_mut().extend_from_slice(bytes)
        })
        .unwrap();
        (terminal, replies)
    }

    #[test]
    fn device_attributes_advertises_osc52_clipboard() {
        let (mut terminal, replies) = test_terminal();
        terminal.vt_write(b"\x1b[c");
        assert_eq!(replies.borrow().as_slice(), b"\x1b[?62;22;52c");
    }

    #[test]
    fn size_report_answers_csi_14_and_16_t() {
        let (mut terminal, replies) = test_terminal();
        terminal.vt_write(b"\x1b[16t");
        assert_eq!(replies.borrow().as_slice(), b"\x1b[6;32;16t");

        replies.borrow_mut().clear();
        SessionEffects::get_mut(&mut terminal).unwrap().size = SizeReportSize {
            rows: 30,
            columns: 100,
            cell_width: 18,
            cell_height: 36,
        };
        terminal.vt_write(b"\x1b[14t");
        assert_eq!(replies.borrow().as_slice(), b"\x1b[4;1080;1800t");
    }

    #[test]
    fn osc52_write_emits_plain_text() {
        let (mut terminal, _) = test_terminal();
        terminal.vt_write(b"\x1b]52;c;aGVsbG8=\x07");
        let effects = SessionEffects::get_mut(&mut terminal).unwrap();
        assert!(
            matches!(effects.actions.as_slice(), [KomaTermAction::ClipboardWrite(text)] if text == "hello")
        );
    }

    #[test]
    fn osc52_read_is_prohibited_and_emits_no_reply() {
        let (mut terminal, replies) = test_terminal();
        terminal.vt_write(b"\x1b]52;c;?\x07");
        assert!(replies.borrow().is_empty());
    }
}
