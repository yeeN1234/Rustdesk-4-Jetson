//! The opt-in iPhone chat input indicator belongs to the Windows RustDesk tray.
//! The server posts only mode numbers. No text, session IDs or paths are transferred.
use std::{
    cell::Cell,
    fs::Metadata,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    rc::Rc,
    time::{Duration, Instant},
};
use tao::{event_loop::EventLoopBuilder, platform::windows::EventLoopBuilderExtWindows};
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use winapi::{
    shared::windef::{HWND, POINT},
    um::{commctrl::*, winuser::*},
};

pub(crate) const MARKER: &str = "rustdesk-ios-chat-input.on";
const TRAY: &str = "RustDesk.iOSInput.Tray.v3";
const LEGACY: &str = "RustDesk.iOSInput.Status.v2";
const MESSAGE: u32 = WM_APP + 0x355;

pub(crate) fn enabled(m: &Metadata) -> bool {
    m.is_file() && m.len() == 0
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(crate) fn notify(code: usize) {
    // The legacy companion is a fallback for users who hide the RustDesk tray.
    for title in [TRAY, LEGACY] {
        unsafe {
            let window = FindWindowExW(HWND_MESSAGE, null_mut(), null(), wide(title).as_ptr());
            if !window.is_null() && PostMessageW(window, MESSAGE, code, 0) != 0 {
                return;
            }
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
enum Mode {
    Ready,
    Chat,
    Writing,
    Continuous,
    Paused,
    Once,
}

impl Mode {
    fn from_message(code: usize, data: isize) -> Option<Self> {
        if data != 0 {
            return None;
        }
        Some(match code {
            1 => Self::Chat,
            2 => Self::Writing,
            3 => Self::Continuous,
            4 => Self::Paused,
            5 => Self::Once,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Ready => "手機輸入 · 已就緒",
            Self::Chat => "手機輸入 · 一般聊天",
            Self::Writing => "手機輸入 · 整段輸入",
            Self::Continuous => "手機輸入 · 連續聽寫",
            Self::Paused => "手機輸入 · 已暫停",
            Self::Once => "手機輸入 · 單次輸入完成",
        }
    }

    fn detail(self) -> &'static str {
        match self {
            Self::Ready | Self::Chat => "在 iPhone 聊天傳送 /輸入 或 /連續 開始",
            Self::Writing => "已綁定文字欄位，傳送 /聊天 可結束",
            Self::Continuous => "繼續寫入同一欄位，傳送 /聊天 可結束",
            Self::Paused => "點選文字欄位後再送 /輸入 或 /連續",
            Self::Once => "已回到一般聊天",
        }
    }
}

// Created, used, and destroyed only on the tray thread.
struct Window(HWND);

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[derive(Default)]
struct Inbox {
    hwnd: Cell<HWND>,
    pending: Cell<Option<Mode>>,
}

impl Inbox {
    fn receive(&self, msg: &MSG) -> bool {
        if msg.message != MESSAGE || msg.hwnd.is_null() || msg.hwnd != self.hwnd.get() {
            return false;
        }
        if let Some(mode) = Mode::from_message(msg.wParam, msg.lParam) {
            self.pending.set(Some(mode));
        }
        true
    }
}

pub(super) struct Status {
    inbox: Rc<Inbox>,
    item: MenuItem,
    mode: Mode,
    checked: Instant,
    tip: Option<(Tip, Instant)>,
    receiver: Option<Window>,
}

impl Status {
    pub(super) fn new(builder: &mut EventLoopBuilder<()>) -> Self {
        let inbox = Rc::new(Inbox::default());
        let listener = inbox.clone();
        // Tao owns a valid MSG for the duration of each callback.
        builder.with_msg_hook(move |msg| listener.receive(unsafe { &*msg.cast::<MSG>() }));
        Self {
            inbox,
            item: MenuItem::new(Mode::Ready.label(), true, None),
            mode: Mode::Ready,
            checked: Instant::now(),
            tip: None,
            receiver: None,
        }
    }

    pub(super) fn refresh(&mut self, menu: &Menu) {
        self.checked = Instant::now();
        let on = std::env::current_exe()
            .and_then(|exe| exe.with_file_name(MARKER).metadata())
            .is_ok_and(|m| enabled(&m));
        if on == self.receiver.is_some() {
            return;
        }
        if on {
            // The message-only window cannot steal focus or create a second icon.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    wide("STATIC").as_ptr(),
                    wide(TRAY).as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if !hwnd.is_null() {
                let receiver = Window(hwnd);
                if menu.insert(&self.item, 1).is_ok() {
                    self.inbox.hwnd.set(hwnd);
                    self.receiver = Some(receiver);
                }
            }
        } else {
            self.reset();
            self.inbox.hwnd.set(null_mut());
            self.receiver = None;
            menu.remove(&self.item).ok();
        }
    }

    pub(super) fn reset(&mut self) {
        self.inbox.pending.set(None);
        self.tip = None;
        self.set_mode(Mode::Ready);
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.item.set_text(mode.label());
            self.mode = mode;
        }
    }

    fn show(&mut self, mode: Mode) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        self.tip = None;
        self.tip = Tip::show(receiver.0, mode).map(|tip| (tip, Instant::now()));
    }

    pub(super) fn clicked(&mut self, event: &MenuEvent, menu: &Menu) -> bool {
        if event.id != self.item.id() {
            return false;
        }
        self.refresh(menu);
        self.show(self.mode);
        true
    }

    pub(super) fn tick(&mut self, menu: &Menu) {
        if self.checked.elapsed() >= Duration::from_secs(5) {
            self.refresh(menu);
        }
        if let Some(mode) = self.inbox.pending.take() {
            self.set_mode(if mode == Mode::Once { Mode::Chat } else { mode });
            self.show(mode);
        }
        if self
            .tip
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(4))
        {
            self.tip = None;
        }
    }
}

// Native tracking tips are non-activating. Keep the UTF-16 buffers alive until
// after the control has been destroyed, even when a later mode supersedes it.
struct Tip {
    _window: Window,
    _title: Vec<u16>,
    _detail: Vec<u16>,
}

impl Tip {
    fn show(owner: HWND, mode: Mode) -> Option<Self> {
        let title = wide(mode.label());
        let mut detail = wide(mode.detail());
        unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                wide(TOOLTIPS_CLASS).as_ptr(),
                null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX | TTS_BALLOON,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            if hwnd.is_null() {
                return None;
            }
            let window = Window(hwnd);
            let mut tool: TTTOOLINFOW = zeroed();
            // Exclude the trailing lpReserved pointer for applications without a v6 manifest.
            tool.cbSize = (size_of::<TTTOOLINFOW>() - size_of::<*mut ()>()) as u32;
            tool.uFlags = TTF_TRACK | TTF_TRANSPARENT;
            tool.hwnd = owner;
            tool.uId = 1;
            tool.lpszText = detail.as_mut_ptr();
            let info = &tool as *const _ as isize;
            if SendMessageW(hwnd, TTM_ADDTOOLW, 0, info) == 0 {
                return None;
            }
            let icon = if mode == Mode::Paused {
                TTI_WARNING
            } else {
                TTI_INFO
            };
            SendMessageW(hwnd, TTM_SETTITLEW, icon, title.as_ptr() as isize);
            let mut point: POINT = zeroed();
            GetCursorPos(&mut point);
            let mut monitor: MONITORINFO = zeroed();
            monitor.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(
                MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) != 0
            {
                point.x = monitor.rcWork.right - 24;
                point.y = monitor.rcWork.bottom - 24;
            }
            let position = point.x as u16 as isize | ((point.y as u16 as isize) << 16);
            SendMessageW(hwnd, TTM_TRACKPOSITION, 0, position);
            SendMessageW(hwnd, TTM_TRACKACTIVATE, 1, info);
            Some(Self {
                _window: window,
                _title: title,
                _detail: detail,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_five_display_modes_are_accepted() {
        use Mode::*;
        for (index, mode) in [Chat, Writing, Continuous, Paused, Once].iter().enumerate() {
            assert_eq!(Mode::from_message(index + 1, 0), Some(*mode));
            assert_eq!(Mode::from_message(index + 1, 1), None);
        }
        for bad in [0, 6, usize::MAX] {
            assert_eq!(Mode::from_message(bad, 0), None);
        }
    }

    #[test]
    fn other_windows_and_payloads_cannot_change_the_tray() {
        let inbox = Inbox::default();
        let mut msg: MSG = unsafe { zeroed() };
        msg.message = MESSAGE;
        msg.wParam = 3;
        assert!(!inbox.receive(&msg));
        inbox.hwnd.set(HWND_MESSAGE);
        msg.hwnd = HWND_TOPMOST;
        assert!(!inbox.receive(&msg));
        msg.hwnd = HWND_MESSAGE;
        msg.message += 1;
        assert!(!inbox.receive(&msg));
        assert_eq!(inbox.pending.take(), None);
        msg.message = MESSAGE;
        assert!(inbox.receive(&msg));
        msg.wParam = 4;
        msg.lParam = 1;
        assert!(inbox.receive(&msg));
        assert_eq!(inbox.pending.take(), Some(Mode::Continuous));
    }
}
