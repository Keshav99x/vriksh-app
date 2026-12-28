//! Vriksh without its window: an icon beside the clock, notices of Windows, a PC that stays awake while an agent works,
//! and one Vriksh for each data folder.
//!
//! A hidden window on a thread of its own hears all of it. A second start finds that window by the data folder, asks it to
//! show itself, and ends.

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastNotifier};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// What the user did outside the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// The icon was clicked, or Vriksh was started a second time.
    Open,
    /// The notice of this chat was clicked.
    Chat(i64),
    Quit,
}

/// What there is of Vriksh outside its window.
pub trait Outside {
    /// Shows the icon with these words, and what its menu says for quitting, or takes it away. Returns false if Windows
    /// did not do it.
    fn icon(&mut self, words: Option<(&str, &str)>) -> bool;
    /// Shows a notice for this chat, in place of the one before.
    fn notice(&mut self, chat: i64, title: &str, text: &str);
    fn take_back(&mut self, chat: i64);
    fn stay_awake(&mut self, on: bool);
    fn heard(&mut self) -> Option<Heard>;
}

type Wake = Box<dyn Fn() + Send>;

const CLASS: &str = "VrikshBackground";
/// Something happened at the icon.
const AT_ICON: u32 = WM_APP + 1;
/// A second start. The answer tells that somebody is there.
const SHOW: u32 = WM_APP + 2;
/// Shows the icon with these words, or takes it away.
const ICON: u32 = WM_APP + 3;
const HERE: isize = 0x5652;
const OPEN: usize = 1;
const QUIT: usize = 2;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The same for every way of writing the folder.
fn name_of(data: &Path) -> String {
    let whole = std::fs::canonicalize(data).unwrap_or_else(|_| data.to_owned());
    whole.display().to_string().to_lowercase()
}

/// Asks the Vriksh that has this data folder to show its window. Returns false if there is none that hears it.
pub fn show_running(data: &Path) -> bool {
    let (class, name) = (wide(CLASS), wide(&name_of(data)));
    unsafe {
        let window = FindWindowW(class.as_ptr(), name.as_ptr());
        if window.is_null() {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        // Otherwise Windows only lets its button blink.
        AllowSetForegroundWindow(process);
        let mut answer = 0;
        SendMessageTimeoutW(window, SHOW, 0, 0, SMTO_ABORTIFHUNG, 3000, &mut answer) != 0 && answer as isize == HERE
    }
}

struct Inner {
    tell: Sender<Heard>,
    wake: Wake,
    /// The words of the icon while it is there, and what its menu says for quitting.
    icon: Option<(String, String)>,
    /// Sent to all windows when the bar with the icons was started anew.
    bar_is_new: u32,
}

impl Inner {
    fn say(&self, heard: Heard) {
        // Fails only while the app is closing.
        let _ = self.tell.send(heard);
        (self.wake)();
    }

    fn put_icon(&self, window: HWND, what: u32) -> bool {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = AT_ICON;
        unsafe {
            // The number that `build.rs` gives it. A test has none, and gets the usual one of Windows.
            let own = LoadImageW(GetModuleHandleW(null()), std::ptr::without_provenance(1), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED);
            data.hIcon = if own.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { own };
            let words = self.icon.as_ref().map_or("Vriksh", |words| &words.0);
            let room = data.szTip.len() - 1;
            for (to, from) in data.szTip.iter_mut().zip(words.encode_utf16().take(room)) {
                *to = from;
            }
            Shell_NotifyIconW(what, &data) != 0
        }
    }

    fn menu(&self, window: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            let (open, quit) = (wide("Open Vriksh"), wide(self.icon.as_ref().map_or("Quit", |words| &words.1)));
            AppendMenuW(menu, MF_STRING, OPEN, open.as_ptr());
            AppendMenuW(menu, MF_STRING, QUIT, quit.as_ptr());
            SetMenuDefaultItem(menu, OPEN as u32, 0);
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            // Without this, a click elsewhere does not close the menu.
            SetForegroundWindow(window);
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, window, null());
            DestroyMenu(menu);
            match chosen as usize {
                OPEN => self.say(Heard::Open),
                QUIT => self.say(Heard::Quit),
                _ => {}
            }
        }
    }
}

unsafe extern "system" fn hears(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let inner = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Inner;
    if inner.is_null() {
        return DefWindowProcW(window, message, w, l);
    }
    match message {
        SHOW => {
            (*inner).say(Heard::Open);
            return HERE;
        }
        AT_ICON => {
            match l as u32 {
                WM_LBUTTONUP => (*inner).say(Heard::Open),
                WM_RBUTTONUP => (*inner).menu(window),
                _ => {}
            }
            return 0;
        }
        ICON => {
            let words = (w != 0).then(|| *Box::from_raw(w as *mut (String, String)));
            let was = std::mem::replace(&mut (*inner).icon, words).is_some();
            let is = (*inner).icon.is_some();
            let done = match (was, is) {
                (_, true) => was && (*inner).put_icon(window, NIM_MODIFY) || (*inner).put_icon(window, NIM_ADD),
                (true, false) => (*inner).put_icon(window, NIM_DELETE),
                (false, false) => true,
            };
            if is && !done {
                (*inner).icon = None;
            }
            return isize::from(done);
        }
        WM_CLOSE => {
            DestroyWindow(window);
            return 0;
        }
        WM_DESTROY => {
            if (*inner).icon.is_some() {
                (*inner).put_icon(window, NIM_DELETE);
            }
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Box::from_raw(inner));
            PostQuitMessage(0);
            return 0;
        }
        _ if message == (*inner).bar_is_new && (*inner).icon.is_some() => _ = (*inner).put_icon(window, NIM_ADD),
        _ => {}
    }
    DefWindowProcW(window, message, w, l)
}

/// The hidden window. It goes with this.
struct Background {
    window: isize,
    thread: Option<JoinHandle<()>>,
    heard: Receiver<Heard>,
}

impl Background {
    /// `wake` is called whenever there is something to hear.
    fn start(data: &Path, wake: impl Fn() + Send + 'static) -> Option<Self> {
        let (tell, heard) = channel();
        let (made, there) = channel();
        let name = name_of(data);
        let thread = std::thread::spawn(move || unsafe {
            let (class, name, new_bar) = (wide(CLASS), wide(&name), wide("TaskbarCreated"));
            let module = GetModuleHandleW(null());
            let mut kind: WNDCLASSW = std::mem::zeroed();
            kind.lpfnWndProc = Some(hears);
            kind.hInstance = module;
            kind.lpszClassName = class.as_ptr();
            // The second time in one process it is there already.
            RegisterClassW(&kind);
            let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), module, null());
            if !window.is_null() {
                let inner = Inner { tell, wake: Box::new(wake), icon: None, bar_is_new: RegisterWindowMessageW(new_bar.as_ptr()) };
                SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(Box::new(inner)) as isize);
            }
            let _ = made.send(window as isize);
            if window.is_null() {
                return;
            }
            let mut message = std::mem::zeroed();
            while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        });
        let window = there.recv().ok().filter(|window| *window != 0)?;
        Some(Self { window, thread: Some(thread), heard })
    }

    fn icon(&self, words: Option<(&str, &str)>) -> bool {
        let words = words.map_or(0, |(words, quit)| Box::into_raw(Box::new((words.to_owned(), quit.to_owned()))) as usize);
        unsafe { SendMessageW(self.window as HWND, ICON, words, 0) != 0 }
    }

    fn heard(&self) -> Option<Heard> {
        self.heard.try_recv().ok()
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        unsafe { PostMessageW(self.window as HWND, WM_CLOSE, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// All of it on this PC. It hears a second start from the beginning, also before there is a window.
pub struct Real {
    background: Background,
    /// Windows learns the name of Vriksh only when there is a first notice.
    notices: Option<Notices>,
    data: PathBuf,
    ctx: Arc<OnceLock<egui::Context>>,
}

impl Real {
    pub fn start(data: &Path) -> Option<Self> {
        let ctx = Arc::new(OnceLock::<egui::Context>::new());
        let wake = ctx.clone();
        let background = Background::start(data, move || _ = wake.get().map(egui::Context::request_repaint))?;
        Some(Self { background, notices: None, data: data.to_owned(), ctx })
    }

    /// From now on this window is told when there is something to hear.
    pub fn wake(&self, ctx: &egui::Context) {
        let _ = self.ctx.set(ctx.clone());
    }
}

impl Outside for Real {
    fn icon(&mut self, words: Option<(&str, &str)>) -> bool {
        self.background.icon(words)
    }

    fn notice(&mut self, chat: i64, title: &str, text: &str) {
        if self.notices.is_none() {
            let wake = self.ctx.clone();
            self.notices = Notices::new(&self.data, move || _ = wake.get().map(egui::Context::request_repaint));
        }
        if let Some(notices) = &mut self.notices {
            // The chat shows it too.
            let _ = notices.show(chat, title, text);
        }
    }

    fn take_back(&mut self, chat: i64) {
        if let Some(notices) = &mut self.notices {
            notices.hide(chat);
        }
    }

    /// The screen may turn off. Windows forgets it when Vriksh ends in any way. It counts for the thread that calls it,
    /// which is always the one of the window.
    fn stay_awake(&mut self, on: bool) {
        unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
    }

    fn heard(&mut self) -> Option<Heard> {
        self.background.heard().or_else(|| self.notices.as_ref()?.clicked().map(Heard::Chat))
    }
}

/// The name under which Windows shows the notices of Vriksh.
const APP: &str = "Keshav99x.Vriksh";

/// The notices that Windows shows, by their chat.
struct Notices {
    from: ToastNotifier,
    standing: HashMap<i64, ToastNotification>,
    tell: Sender<i64>,
    wake: Arc<dyn Fn() + Send + Sync>,
    clicked: Receiver<i64>,
}

impl Notices {
    fn new(data: &Path, wake: impl Fn() + Send + Sync + 'static) -> Option<Self> {
        let key = wide(&format!(r"Software\Classes\AppUserModelId\{APP}"));
        let picture = data.join("vriksh.png");
        if !picture.is_file() {
            // Without it the notice has a plain picture.
            let _ = std::fs::write(&picture, include_bytes!("../icons/vriksh.png"));
        }
        for (name, value) in [("DisplayName", "Vriksh".to_owned()), ("IconUri", picture.display().to_string())] {
            let (name, value) = (wide(name), wide(&value));
            let size = size_of_val(value.as_slice()) as u32;
            if unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast::<c_void>(), size) } != ERROR_SUCCESS {
                return None;
            }
        }
        let from = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP)).ok()?;
        let (tell, clicked) = channel();
        Some(Self { from, standing: HashMap::new(), tell, wake: Arc::new(wake), clicked })
    }

    fn show(&mut self, chat: i64, title: &str, text: &str) -> windows::core::Result<()> {
        self.hide(chat);
        let page = XmlDocument::new()?;
        page.LoadXml(&HSTRING::from(xml(title, text)))?;
        let notice = ToastNotification::CreateToastNotification(&page)?;
        let (tell, wake) = (self.tell.clone(), self.wake.clone());
        notice.Activated(&TypedEventHandler::new(move |_, _| {
            let _ = tell.send(chat);
            wake();
            Ok(())
        }))?;
        self.from.Show(&notice)?;
        self.standing.insert(chat, notice);
        Ok(())
    }

    fn hide(&mut self, chat: i64) {
        if let Some(notice) = self.standing.remove(&chat) {
            // It may be gone already.
            let _ = self.from.Hide(&notice);
        }
    }

    fn clicked(&self) -> Option<i64> {
        self.clicked.try_recv().ok()
    }
}

impl Drop for Notices {
    fn drop(&mut self) {
        // A click could not open anything any more.
        for (_, notice) in self.standing.drain() {
            let _ = self.from.Hide(&notice);
        }
    }
}

fn xml(title: &str, text: &str) -> String {
    let safe = |text: &str| -> String {
        text.chars().filter(|c| !c.is_control()).map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            c => c.to_string(),
        }).collect()
    };
    format!("<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>", safe(title), safe(text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_second_start_is_heard_by_the_one_with_the_same_folder() {
        let (one, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert!(!show_running(one.path()));
        let (wake, woken) = channel();
        let running = Background::start(one.path(), move || _ = wake.send(())).unwrap();
        assert!(!show_running(other.path()), "that is another Vriksh");
        assert_eq!(running.heard(), None);
        assert!(show_running(&one.path().join(".")));
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(running.heard(), Some(Heard::Open));
        drop(running);
        assert!(!show_running(one.path()));
    }

    #[test]
    fn a_click_at_the_icon_is_heard() {
        let folder = tempfile::tempdir().unwrap();
        let running = Background::start(folder.path(), || {}).unwrap();
        unsafe { SendMessageW(running.window as HWND, AT_ICON, 1, WM_LBUTTONUP as isize) };
        assert_eq!(running.heard(), Some(Heard::Open));
        // Whether there is a bar for it depends on the PC. Taking it away always works.
        running.icon(Some(("Vriksh, 1 chat is working", "Quit")));
        running.icon(Some((&"long ".repeat(100), "Quit")));
        running.icon(None);
        assert!(running.icon(None));
    }

    /// It shows a real notice for a moment, so it runs only when it is asked for.
    #[test]
    #[ignore]
    fn windows_takes_a_notice() {
        let folder = tempfile::tempdir().unwrap();
        let mut notices = Notices::new(folder.path(), || {}).unwrap();
        notices.show(1, "Vriksh is done", "A try").unwrap();
        notices.show(1, "Vriksh is done", "Another try").unwrap();
        assert_eq!(notices.standing.len(), 1);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(notices.from.Setting().unwrap(), windows::UI::Notifications::NotificationSetting::Enabled);
        notices.hide(1);
        assert!(notices.standing.is_empty() && notices.clicked().is_none());
    }

    #[test]
    fn a_notice_holds_its_words_and_nothing_else() {
        let page = XmlDocument::new().unwrap();
        page.LoadXml(&HSTRING::from(xml("A <b> & \"c\"", "it's\u{0} \u{1f331}"))).unwrap();
        let said = page.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        assert_eq!(said.Item(0).unwrap().InnerText().unwrap(), "A <b> & \"c\"");
        assert_eq!(said.Item(1).unwrap().InnerText().unwrap(), "it's \u{1f331}");
    }
}
