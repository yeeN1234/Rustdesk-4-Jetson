use super::{AuthConnType, Connection, MessageInput};
use crate::common::input::{MOUSE_TYPE_DOWN, MOUSE_TYPE_MASK};
use base::message_proto::{message, ChatMessage, Message, Misc};
use hbb_common::{
    log,
    tokio::{self, sync::oneshot, time::timeout},
};
use std::{mem, time::Duration};
use winapi::{
    shared::windef::HWND,
    um::{processthreadsapi::GetCurrentThreadId, winuser::*},
};
use windows::Win32::{
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::{
        CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextEditPattern,
        IUIAutomationValuePattern, UIA_EditControlTypeId, UIA_TextEditPatternId,
        UIA_ValuePatternId,
    },
};

const PAUSED: &str = "輸入已暫停。請點選文字欄位再送 /輸入 或 /連續，或以 /聊天 回到聊天。";
const FAILED: &str = "無法確認輸入結果，請檢查畫面後再送 /輸入。";
const MAX_BYTES: usize = 8192;

#[derive(Default)]
pub(super) enum Mode {
    #[default]
    Disabled,
    Chat,
    Writing,
    Continuous,
    // A message intended for the editor must never fall through to the chat window.
    Paused,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Target {
    window: usize,
    field: usize,
    thread: u32,
}

enum Action<'a> {
    Pass,
    Reply(&'static str),
    Bind,
    Dictate,
    Insert,
    Once(&'a str),
}

impl Mode {
    pub(super) async fn for_peer(platform: &str) -> Self {
        if !matches!(platform, "iOS" | "Unknown: iOS") {
            return Self::Disabled;
        }
        let Ok(exe) = std::env::current_exe() else {
            log::trace!("Cannot locate iOS chat input switch");
            return Self::Disabled;
        };
        let flag = exe.with_file_name("rustdesk-ios-chat-input.on");
        match tokio::fs::metadata(flag).await {
            Ok(m) if m.is_file() && m.len() == 0 => {
                Self::Chat.notify(false);
                Self::Chat
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                log::trace!("Cannot check iOS chat input switch: {e}");
                Self::Disabled
            }
            _ => Self::Disabled,
        }
    }

    fn active(&self) -> bool {
        matches!(self, Self::Writing | Self::Continuous)
    }

    // Only a display code crosses the desktop boundary. No text or connection identifiers.
    fn notify(&self, once: bool) {
        let code = match self {
            Self::Disabled => return,
            Self::Chat if once => 5,
            Self::Chat => 1,
            Self::Writing => 2,
            Self::Continuous => 3,
            Self::Paused => 4,
        };
        let name: Vec<u16> = "RustDesk.iOSInput.Status.v2\0".encode_utf16().collect();
        unsafe {
            let window = FindWindowExW(
                HWND_MESSAGE,
                std::ptr::null_mut(),
                std::ptr::null(),
                name.as_ptr(),
            );
            if !window.is_null() && PostMessageW(window, WM_APP + 0x355, code, 0) == 0 {
                log::trace!(
                    "Could not display iOS input status: {}",
                    std::io::Error::last_os_error()
                );
            }
        }
    }

    fn loses_focus(&self, msg: &Message) -> bool {
        // Several web inputs may share one native focus handle.
        // Continuous dictation rechecks the original field before every insertion instead.
        matches!(self, Self::Writing)
            && match &msg.union {
                Some(message::Union::MouseEvent(m)) => m.mask & MOUSE_TYPE_MASK == MOUSE_TYPE_DOWN,
                Some(message::Union::PointerDeviceEvent(_) | message::Union::KeyEvent(_)) => true,
                _ => false,
            }
    }

    fn action<'a>(&mut self, text: &'a str, keyboard: bool) -> Action<'a> {
        if matches!(self, Self::Disabled) {
            return Action::Pass;
        }
        let bind = matches!(text, "/輸入" | "／輸入" | "/type");
        let dictate = matches!(text, "/連續" | "／連續" | "/dictate");
        let once = text.split_once([' ', '\u{3000}']).and_then(|(cmd, body)| {
            matches!(cmd, "/輸入" | "／輸入" | "/type")
                .then(|| body.trim_start_matches([' ', '\u{3000}']))
        });
        if matches!(text, "/聊天" | "／聊天" | "/chat") {
            *self = Self::Chat;
            return Action::Reply("已切回一般聊天。");
        }
        if !bind && !dictate && once.is_none() && matches!(self, Self::Chat) {
            return Action::Pass;
        }
        if !keyboard {
            *self = Self::Paused;
            return Action::Reply("未取得鍵盤權限，沒有輸入。");
        }
        if bind {
            return Action::Bind;
        }
        if dictate {
            return Action::Dictate;
        }
        if once.is_none() && !self.active() {
            return Action::Reply(PAUSED);
        }
        let text = once.unwrap_or(text);
        if text.len() > MAX_BYTES {
            return Action::Reply("訊息太長，請分段傳送。");
        }
        if text.is_empty()
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\r' | '\n'))
        {
            return Action::Reply("空白訊息或包含控制字元，沒有輸入。");
        }
        once.map_or(Action::Insert, Action::Once)
    }

    fn completed(&mut self, action: Action<'_>) -> &'static str {
        match action {
            Action::Bind => {
                *self = Self::Writing;
                "已開啟整段輸入。傳送文字即可輸入，不會按 Enter。送 /聊天 可結束。"
            }
            Action::Dictate => {
                *self = Self::Continuous;
                "已開啟連續聽寫。每次送出都會寫入同一欄位。送 /聊天 可結束。"
            }
            Action::Once(_) => {
                *self = Self::Chat;
                "已輸入一次，已回到一般聊天。"
            }
            _ => "文字已送出。",
        }
    }
}

impl Connection<'_> {
    pub(super) fn pause_ios_chat(&mut self) {
        if self.ios_chat.active() {
            self.ios_chat = Mode::Paused;
            self.clear_ios_field();
            self.ios_chat.notify(false);
        }
    }

    fn clear_ios_field(&self) {
        if self
            .tx_input
            .send(MessageInput::IosChat(Request::Clear))
            .is_err()
        {
            log::trace!("iOS chat input thread already closed");
        }
    }

    pub(super) fn observe_ios_chat_focus(&mut self, msg: &Message) {
        if self.ios_chat.loses_focus(msg) {
            self.pause_ios_chat();
        }
    }

    pub(super) async fn handle_ios_chat(&mut self, text: &str) -> bool {
        if matches!(self.ios_chat, Mode::Disabled)
            || self.authed_conn_type() != Some(AuthConnType::Remote)
        {
            return false;
        }
        let writing = self.ios_chat.active();
        let keyboard = self.peer_keyboard_enabled();
        let action = self.ios_chat.action(text, keyboard);
        let once = matches!(action, Action::Once(_));
        let reply = match action {
            Action::Pass => return false,
            Action::Reply(s) => {
                if writing && !self.ios_chat.active() {
                    self.clear_ios_field();
                }
                s
            }
            action => {
                let payload = match action {
                    Action::Bind | Action::Dictate => None,
                    Action::Once(body) => Some(body),
                    _ => Some(text),
                };
                if let Some(filter) = &mut self.ios_zhuyin {
                    filter.clear();
                }
                match self.send_ios_text(payload, once).await {
                    Ok(()) => self.ios_chat.completed(action),
                    Err(reason) => {
                        self.ios_chat = Mode::Paused;
                        reason
                    }
                }
            }
        };
        self.ios_chat.notify(once);
        self.update_auto_disconnect_timer();
        let mut misc = Misc::new();
        misc.set_chat_message(ChatMessage {
            text: reply.into(),
            ..Default::default()
        });
        let mut msg = Message::new();
        msg.set_misc(misc);
        self.send(msg).await;
        true
    }

    async fn send_ios_text(&mut self, text: Option<&str>, once: bool) -> Result<(), &'static str> {
        let (done, result) = oneshot::channel();
        let request = Request::Input {
            text: text.map(str::to_owned),
            once,
            done,
        };
        self.tx_input
            .send(MessageInput::IosChat(request))
            .map_err(|_| FAILED)?;
        timeout(Duration::from_secs(2), result)
            .await
            .map_err(|_| FAILED)?
            .map_err(|_| FAILED)?
    }
}

// The input thread owns the focused element, in order with mouse/keyboard operations.
// Never transfer COM interfaces to the async connection task.
pub(super) enum Request {
    Clear,
    Input {
        text: Option<String>,
        once: bool,
        done: oneshot::Sender<Result<(), &'static str>>,
    },
}

pub(super) struct Field {
    target: Target,
    editor: Option<AccessibleEditor>,
}

impl Request {
    pub(super) fn run(self, field: &mut Option<Field>) {
        let Self::Input { text, once, done } = self else {
            *field = None;
            return;
        };
        // Bind and insert a one-shot in one queue item so no mouse event can split them.
        let result = Self::execute(field, text.as_deref(), once, &done);
        if once || result.is_err() {
            *field = None;
        }
        if done.send(result).is_err() {
            *field = None;
            log::trace!("iOS chat input response expired");
        }
    }

    fn execute(
        field: &mut Option<Field>,
        text: Option<&str>,
        once: bool,
        done: &oneshot::Sender<Result<(), &'static str>>,
    ) -> Result<(), &'static str> {
        if done.is_closed() || crate::platform::windows::is_locked() || !default_desktop() {
            return Err(PAUSED);
        }
        let current = Target::current().ok_or(PAUSED)?;
        let style = current.edit_style()?;
        if once || text.is_none() {
            *field = None;
            let editor = if style.is_none() {
                Some(AccessibleEditor::capture()?)
            } else {
                None
            };
            *field = Some(Field {
                target: current,
                editor,
            });
        }
        let Some(text) = text else {
            return Ok(());
        };
        let bound = field.as_ref().ok_or(PAUSED)?;
        if current != bound.target || style.is_none() != bound.editor.is_some() {
            return Err(PAUSED);
        }
        if text.contains(['\r', '\n', '\u{2028}', '\u{2029}'])
            && !style.is_some_and(|s| s & ES_MULTILINE != 0)
        {
            return Err("此欄位無法安全插入換行。請送 /輸入 後分段傳送。");
        }
        if let Some(editor) = &bound.editor {
            editor.recheck()?;
        }
        if done.is_closed() || Target::current() != Some(current) || !default_desktop() {
            return Err(PAUSED);
        }
        if style.is_some() {
            current.replace_selection(text)
        } else {
            send_unicode(text)
        }
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct AccessibleEditor {
    element: IUIAutomationElement,
    client: IUIAutomation2,
    // Drop the interfaces before leaving the apartment.
    _apartment: Apartment,
}

impl AccessibleEditor {
    fn capture() -> Result<Self, &'static str> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|_| PAUSED)?;
            let apartment = Apartment;
            let client: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                    .map_err(|_| PAUSED)?;
            client.SetConnectionTimeout(350).map_err(|_| PAUSED)?;
            client.SetTransactionTimeout(350).map_err(|_| PAUSED)?;
            let element = Self::focused(&client)?;
            Ok(Self {
                element,
                client,
                _apartment: apartment,
            })
        }
    }

    fn focused(client: &IUIAutomation2) -> Result<IUIAutomationElement, &'static str> {
        const NOT_EDITABLE: &str = "無法確認可編輯欄位。請點選一般文字欄位後再送 /輸入。";
        unsafe {
            let e = client.GetFocusedElement().map_err(|_| PAUSED)?;
            if !e.CurrentIsEnabled().map_err(|_| PAUSED)?.as_bool()
                || !e.CurrentHasKeyboardFocus().map_err(|_| PAUSED)?.as_bool()
                || e.CurrentIsPassword().map_err(|_| PAUSED)?.as_bool()
            {
                return Err(NOT_EDITABLE);
            }
            // Check capabilities only. Never request the text or the value.
            if let Ok(value) =
                e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            {
                if value.CurrentIsReadOnly().map_err(|_| PAUSED)?.as_bool() {
                    return Err(NOT_EDITABLE);
                }
            } else if e.CurrentControlType().map_err(|_| PAUSED)? != UIA_EditControlTypeId
                && e.GetCurrentPatternAs::<IUIAutomationTextEditPattern>(UIA_TextEditPatternId)
                    .is_err()
            {
                return Err(NOT_EDITABLE);
            }
            Ok(e)
        }
    }

    fn recheck(&self) -> Result<(), &'static str> {
        let now = Self::focused(&self.client)?;
        if unsafe { self.client.CompareElements(&self.element, &now) }
            .map_err(|_| PAUSED)?
            .as_bool()
        {
            Ok(())
        } else {
            Err(PAUSED)
        }
    }
}

fn default_desktop() -> bool {
    let mut name = [0u16; 32];
    let mut needed = 0;
    unsafe {
        let desk = GetThreadDesktop(GetCurrentThreadId());
        !desk.is_null()
            && GetUserObjectInformationW(
                desk as _,
                UOI_NAME as _,
                name.as_mut_ptr().cast(),
                mem::size_of_val(&name) as _,
                &mut needed,
            ) != 0
            && name
                .iter()
                .copied()
                .take_while(|v| *v != 0)
                .eq("Default".encode_utf16())
            && !crate::platform::windows::desktop_changed()
    }
}

impl Target {
    fn current() -> Option<Self> {
        unsafe {
            let mut info: GUITHREADINFO = mem::zeroed();
            info.cbSize = mem::size_of::<GUITHREADINFO>() as _;
            if GetGUIThreadInfo(0, &mut info) == 0
                || info.flags
                    & (GUI_INMOVESIZE | GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE)
                    != 0
                || info.hwndActive.is_null()
                || info.hwndActive != GetForegroundWindow()
                || IsWindowVisible(info.hwndFocus) == 0
                || IsWindowEnabled(info.hwndFocus) == 0
            {
                return None;
            }
            let thread = GetWindowThreadProcessId(info.hwndFocus, std::ptr::null_mut());
            (thread != 0).then_some(Self {
                window: info.hwndActive as usize,
                field: info.hwndFocus as usize,
                thread,
            })
        }
    }

    fn edit_style(self) -> Result<Option<u32>, &'static str> {
        let mut name = [0u16; 64];
        let hwnd = self.field as HWND;
        let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as _) };
        if n <= 0 {
            return Err(PAUSED);
        }
        let class = String::from_utf16_lossy(&name[..n as usize]).to_ascii_lowercase();
        if !matches!(
            class.as_str(),
            "edit" | "richedit" | "richedit20w" | "richedit50w" | "richeditd2dpt"
        ) {
            return Ok(None);
        }
        let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
        if style & (ES_READONLY | ES_PASSWORD) != 0
            || self.edit_message(EM_GETPASSWORDCHAR, 0, 0)? != 0
        {
            return Err("此欄位為唯讀或密碼欄位。請改選文字欄位後再送 /輸入。");
        }
        Ok(Some(style))
    }

    fn edit_message(self, message: u16, w: usize, l: isize) -> Result<usize, &'static str> {
        let mut result = 0;
        let ok = unsafe {
            SendMessageTimeoutW(
                self.field as HWND,
                message.into(),
                w,
                l,
                SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                350,
                &mut result,
            )
        };
        if ok == 0 {
            Err(FAILED)
        } else {
            Ok(result)
        }
    }

    fn replace_selection(self, text: &str) -> Result<(), &'static str> {
        let text = text
            .replace("\r\n", "\n")
            .replace(['\r', '\u{2028}', '\u{2029}'], "\n")
            .replace('\n', "\r\n");
        let wide: Vec<_> = text.encode_utf16().chain([0]).collect();
        self.edit_message(EM_REPLACESEL, 1, wide.as_ptr() as isize)?;
        Ok(())
    }
}

fn send_unicode(text: &str) -> Result<(), &'static str> {
    if [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(*k) < 0 })
    {
        return Err(PAUSED);
    }
    let mut events = Vec::with_capacity(text.len() * 2);
    for unit in text.encode_utf16() {
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let mut event: INPUT = unsafe { mem::zeroed() };
            event.type_ = INPUT_KEYBOARD;
            let key = unsafe { event.u.ki_mut() };
            key.dwFlags = flags;
            key.wScan = unit;
            key.dwExtraInfo = enigo::ENIGO_INPUT_EXTRA_VALUE;
            events.push(event);
        }
    }
    let count = unsafe {
        SendInput(
            events.len() as _,
            events.as_mut_ptr(),
            mem::size_of::<INPUT>() as _,
        )
    };
    if count as usize == events.len() {
        Ok(())
    } else {
        Err(FAILED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELD: Target = Target {
        window: 1,
        field: 2,
        thread: 3,
    };

    #[test]
    fn chat_only_types_after_opt_in_and_returns_to_chat() {
        let mut mode = Mode::Chat;
        assert!(matches!(Mode::Disabled.action("/輸入", true), Action::Pass));
        assert!(matches!(mode.action("你好", true), Action::Pass));
        assert!(matches!(mode.action("/輸入", true), Action::Bind));
        mode = Mode::Writing;
        assert!(matches!(
            mode.action("用注音輸入，測試一段話😊", true),
            Action::Insert
        ));
        assert!(matches!(mode.action("/聊天", true), Action::Reply(_)));
        assert!(matches!(mode.action("你好", true), Action::Pass));
    }

    #[test]
    fn lost_permission_or_click_requires_explicit_rebinding() {
        let mut mode = Mode::Writing;
        assert!(matches!(mode.action("甲", false), Action::Reply(_)));
        assert!(matches!(mode.action("乙", true), Action::Reply(PAUSED)));
        mode = Mode::Writing;
        let mut click = Message::new();
        click.mut_mouse_event().mask = MOUSE_TYPE_DOWN;
        assert!(mode.loses_focus(&click));
        assert!(matches!(mode.action("/type", true), Action::Bind));
    }

    #[test]
    fn one_shot_strips_the_command_and_returns_to_chat() {
        let mut mode = Mode::Chat;
        assert!(matches!(mode.action("/輸入法", true), Action::Pass));
        assert!(matches!(mode.action("/輸入 今天", false), Action::Reply(_)));
        for message in [
            "/輸入 今天下午三點",
            "／輸入　今天下午三點",
            "/type 今天下午三點",
        ] {
            let action = mode.action(message, true);
            assert!(matches!(action, Action::Once("今天下午三點")));
            assert!(mode.completed(action).contains("已回到一般聊天"));
            assert!(matches!(mode.action("下一則是聊天", true), Action::Pass));
        }
        assert!(matches!(
            mode.action("/輸入 甲\t乙", true),
            Action::Reply(_)
        ));
    }

    #[test]
    fn continuous_dictation_keeps_the_binding_across_caret_moves() {
        let mut mode = Mode::Chat;
        let action = mode.action("/連續", true);
        assert!(matches!(action, Action::Dictate));
        assert!(mode.completed(action).contains("連續聽寫"));
        let mut click = Message::new();
        click.mut_mouse_event().mask = MOUSE_TYPE_DOWN;
        for text in ["第一段", "第二段"] {
            assert!(!mode.loses_focus(&click));
            let action = mode.action(text, true);
            assert!(matches!(action, Action::Insert));
            assert_eq!(mode.completed(action), "文字已送出。");
        }
        assert!(matches!(mode.action("禁止輸入", false), Action::Reply(_)));
        assert!(matches!(
            mode.action("不能轉成聊天", true),
            Action::Reply(PAUSED)
        ));
        assert!(matches!(mode.action("/聊天", true), Action::Reply(_)));
        assert!(matches!(mode.action("一般聊天", true), Action::Pass));
    }

    #[test]
    fn multiline_replaces_only_the_selected_text_without_enter() {
        use std::ptr::null_mut;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide("甲乙丙").as_ptr(),
                WS_POPUP | ES_MULTILINE,
                0,
                0,
                256,
                128,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            assert!(!hwnd.is_null());
            let field = Target {
                field: hwnd as usize,
                ..FIELD
            };
            SendMessageW(hwnd, EM_SETSEL.into(), 1, 2);
            let inserted = field.replace_selection("語音😊\n注音");
            let mut buf = [0u16; 64];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            assert_ne!(DestroyWindow(hwnd), 0);
            inserted.unwrap();
            assert_eq!(
                String::from_utf16(&buf[..n as usize]).unwrap(),
                "甲語音😊\r\n注音丙"
            );
        }
    }
}
