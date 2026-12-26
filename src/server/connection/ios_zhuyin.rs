use crate::common::input::{MOUSE_TYPE_DOWN, MOUSE_TYPE_MASK};
use base::message_proto::{key_event, message, ControlKey, KeyEvent, KeyboardMode, Message};
use hbb_common::{log, tokio};
use winapi::um::winuser::{GetGUIThreadInfo, GUITHREADINFO};

type Focus = (usize, usize);
// Enough for two four-symbol syllables, regardless of incoming packet size.
const MAX_MARKED_BYTES: usize = 24;

fn focus() -> Option<Focus> {
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        if GetGUIThreadInfo(0, &mut info) == 0
            || info.hwndActive.is_null()
            || info.hwndFocus.is_null()
        {
            return None;
        }
        Some((info.hwndActive as usize, info.hwndFocus as usize))
    }
}

fn phonetic(c: char) -> bool {
    matches!(c, 'ㄅ'..='ㄩ' | 'ˊ' | 'ˇ' | 'ˋ' | '˙')
}

// The iOS soft keyboard sends its marked suffix as ordinary text, followed
// by a Backspace per replaced symbol. Neither event carries a composing bit.
#[derive(Default)]
pub(super) struct Filter {
    pending: String,
    target: Option<Focus>,
}

impl Filter {
    pub(super) async fn for_peer(platform: &str) -> Option<Self> {
        // whoami 1.6.0 formats Platform::Unknown("iOS") as "Unknown: iOS".
        if !matches!(platform, "iOS" | "Unknown: iOS") {
            return None;
        }
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(e) => {
                log::trace!("Cannot locate iOS Zhuyin switch: {e}");
                return None;
            }
        };
        match tokio::fs::metadata(exe.with_file_name("rustdesk-ios-zhuyin.on")).await {
            Ok(m) if m.is_file() => Some(Self::default()),
            Ok(_) => None,
            Err(e) => {
                log::trace!("iOS Zhuyin switch unavailable: {e}");
                None
            }
        }
    }

    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.target = None;
    }

    pub(super) fn consume(&mut self, msg: &mut Message) -> bool {
        match msg.union.as_mut() {
            Some(message::Union::KeyEvent(key)) => return self.key(key),
            Some(message::Union::MouseEvent(m)) if m.mask & MOUSE_TYPE_MASK == MOUSE_TYPE_DOWN => {
                self.target = None;
            }
            Some(message::Union::PointerDeviceEvent(_)) => self.target = None,
            _ => {}
        }
        false
    }

    fn hold(&mut self, suffix: &str) -> bool {
        let current = focus();
        if self.pending.is_empty() {
            self.target = current;
        } else if self.target != current {
            // Keep pairing Backspace even when we cannot verify the target.
            self.target = None;
        }
        if self.pending.len() + suffix.len() > MAX_MARKED_BYTES {
            return false;
        }
        self.pending.push_str(suffix);
        true
    }

    fn key(&mut self, key: &mut KeyEvent) -> bool {
        if key.mode.enum_value() != Ok(KeyboardMode::Legacy)
            || !key.modifiers.is_empty()
            || key.down
        {
            self.clear();
            return false;
        }
        match key.union.as_mut() {
            Some(key_event::Union::ControlKey(code)) if key.press && !self.pending.is_empty() => {
                match code.enum_value() {
                    Ok(ControlKey::Backspace) => {
                        self.pending.pop();
                        return true;
                    }
                    // Explicitly commit literal Zhuyin with Space, never on an
                    // idle timer. Do not replay it into a different control.
                    Ok(ControlKey::Space) if self.target.is_some() && self.target == focus() => {
                        self.pending.push(' ');
                        key.set_seq(std::mem::take(&mut self.pending));
                        self.target = None;
                        return false;
                    }
                    _ => {}
                }
            }
            Some(key_event::Union::Chr(n)) if key.press => {
                if let Some(c) = char::from_u32(*n).filter(|c| phonetic(*c)) {
                    if self.hold(c.encode_utf8(&mut [0; 4])) {
                        return true;
                    }
                    if self.target.is_some() {
                        self.pending.push(c);
                        key.set_seq(std::mem::take(&mut self.pending));
                    }
                }
            }
            Some(key_event::Union::Seq(text)) if !key.press => {
                // A candidate and the start of the next syllable may arrive
                // together. Never hold the already committed prefix.
                let end = text.trim_end_matches(phonetic).len();
                if end != 0 {
                    self.clear();
                }
                if end < text.len() && self.hold(&text[end..]) {
                    text.truncate(end);
                    return text.is_empty();
                }
                if self.target.is_some() {
                    text.insert_str(0, &self.pending);
                }
            }
            _ => {}
        }
        self.clear();
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn back() -> KeyEvent {
        let mut key = KeyEvent::new();
        key.press = true;
        key.set_control_key(ControlKey::Backspace);
        key
    }

    #[test]
    fn consumes_only_the_backspace_paired_with_a_marked_symbol() {
        let mut filter = Filter::default();
        let mut key = KeyEvent::new();
        key.press = true;
        key.set_chr('ㄧ' as u32);
        assert!(filter.key(&mut key));
        let mut rest = KeyEvent::new();
        rest.set_seq("ㄣˊ".into());
        assert!(filter.key(&mut rest));
        for _ in 0..3 {
            assert!(filter.key(&mut back()));
        }
        key.set_chr('音' as u32);
        assert!(!filter.key(&mut key));
        assert_eq!(key.chr(), '音' as u32);
        assert!(!filter.key(&mut back()));
    }

    #[test]
    fn commits_prefix_and_keeps_connections_separate() {
        let mut filter = Filter::default();
        let mut key = KeyEvent::new();
        key.set_seq("一ㄅ".into());
        assert!(!filter.key(&mut key));
        assert_eq!(key.seq(), "一");
        assert!(!Filter::default().key(&mut back()));
        assert!(filter.key(&mut back()));
        key.set_seq("半".into());
        assert!(!filter.key(&mut key));
        assert_eq!(key.seq(), "半");
    }

    #[test]
    fn leaves_shortcuts_and_mapped_keys_alone() {
        let mut filter = Filter::default();
        let mut key = back();
        key.set_chr('ㄅ' as u32);
        assert!(filter.key(&mut key));
        let mut shortcut = back();
        shortcut.modifiers.push(ControlKey::Control.into());
        assert!(!filter.key(&mut shortcut));
        key.mode = KeyboardMode::Map.into();
        assert!(!filter.key(&mut key));
        assert!(!filter.key(&mut back()));
    }
}
