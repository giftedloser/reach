//! Reach's place in the Windows shell, run on a thread of its own with a
//! hidden window and message loop:
//!
//! * an AppBar on the chosen edge reserves the rail's width, so maximized
//!   windows (Remote Desktop's included) stop at the rail;
//! * the dock window sits over that strip, and widens over the desktop when
//!   expanded without reserving more;
//! * a fullscreen window on that display (a fullscreen session) sends the
//!   dock behind it until it leaves;
//! * the global shortcut opens and folds the dock from any app. Folded, the
//!   rail can't be given the keyboard at all, so that shortcut is the only
//!   key Reach answers to and every other one reaches the app in front;
//! * a notification-area icon opens the dock, Settings, or quits.
//!
//! Positioning happens here, not on GPUI's thread, so a move never re-enters
//! GPUI's window procedure mid-update.

use crate::{
    displays::{Display, Target},
    settings::Edge,
};
use futures::channel::mpsc::UnboundedSender;
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicIsize, Ordering},
        mpsc, Arc,
    },
};
use windows_sys::Win32::{
    Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM},
    Graphics::{
        Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND},
        Gdi::{
            EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, DISPLAY_DEVICEW, HDC,
            HMONITOR, MONITORINFO, MONITORINFOEXW,
        },
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
        Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT},
        Shell::{
            SHAppBarMessage, Shell_NotifyIconW, ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS,
            ABM_REMOVE, ABM_SETPOS, ABN_FULLSCREENAPP, ABN_POSCHANGED, APPBARDATA, NIF_ICON,
            NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
        },
        WindowsAndMessaging::*,
    },
};

/// Logical widths, scaled by the display's DPI.
pub const RAIL_W: f32 = 46.0;

const WM_REACH_CMD: u32 = WM_APP + 1;
const WM_REACH_APPBAR: u32 = WM_APP + 2;
const WM_REACH_TRAY: u32 = WM_APP + 3;
/// A second launch asking this one to come forward.
const WM_REACH_SUMMON: u32 = WM_APP + 4;
const TRAY_ID: u32 = 1;
/// The tray menu's items.
const MENU_OPEN: usize = 1;
const MENU_SETTINGS: usize = 2;
const MENU_QUIT: usize = 3;
/// The pinned connections' items, from here up.
const MENU_PINS: usize = 100;
const HOTKEY_ID: i32 = 1;
const MONITORINFOF_PRIMARY: u32 = 1;
/// After displays change, Windows moves and minimizes windows and settles
/// work areas over the next seconds: look again this often, this many times.
const SETTLE_TIMER: usize = 1;
const SETTLE_MS: u32 = 350;
const SETTLE_CHECKS: u32 = 15;
const EMPTY: RECT = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

fn same(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// What the shell tells the app.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The global shortcut, with the dock folded: it is forward and expanded.
    Hotkey,
    /// The global shortcut, with the panel already out.
    Toggle,
    /// The shortcut couldn't be registered (another app holds it).
    HotkeyTaken,
    /// A fullscreen window took over the dock's display, or left.
    Fullscreen(bool),
    /// The monitor the dock was put on, to remember it by.
    Display(String),
    /// The tray menu's Settings: the dock is forward and expanded.
    OpenSettings,
    /// A pinned connection picked from the tray menu, by id.
    Connect(String),
    /// The tray menu's Quit.
    Quit,
}

/// What the app asks of the shell.
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    /// The dock's own window, once GPUI has made it.
    Attach(isize),
    /// Widen over the desktop, or fall back to the rail.
    Expand(bool),
    /// The open panel's width, in points (wider while Settings is open).
    Width(f32),
    /// Whether a fullscreen window on the dock's display covers it.
    Yield(bool),
    /// A session was just started: let it come to the front.
    Started(u32),
    /// Bring a process's main window forward (a running session).
    Activate(u32),
    /// Take the keyboard (the panel is out but another app has it).
    Focus,
    /// The app menu's window, and how far past the dock it reaches over the
    /// desktop, in points.
    Menu(isize, f32),
    /// Move to another edge or display.
    Place(Edge, Target),
    /// Register a different global shortcut (None: no shortcut).
    Hotkey(Option<(u32, u32)>),
    /// The pinned connections, by id and name, for the tray menu.
    Pins(Vec<(String, String)>),
    Quit,
}

pub struct Shell {
    tx: mpsc::Sender<Cmd>,
    hwnd: Arc<AtomicIsize>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Shell {
    pub fn start(
        edge: Edge,
        target: Target,
        hotkey: Option<(u32, u32)>,
        events: UnboundedSender<Event>,
    ) -> Shell {
        let (tx, rx) = mpsc::channel();
        let hwnd = Arc::new(AtomicIsize::new(0));
        let slot = hwnd.clone();
        let thread = std::thread::Builder::new()
            .name("reach-shell".into())
            .spawn(move || run(edge, target, hotkey, events, rx, slot))
            .expect("start the shell thread");
        Shell {
            tx,
            hwnd,
            thread: std::sync::Mutex::new(Some(thread)),
        }
    }

    /// Give the screen edge back and stop. Waits for the shell, so the
    /// strip is released before the process ends.
    pub fn quit(&self) {
        self.send(Cmd::Quit);
        if let Some(t) = self.thread.lock().ok().and_then(|mut t| t.take()) {
            let _ = t.join();
        }
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
        let h = self.hwnd.load(Ordering::Acquire);
        if h != 0 {
            unsafe { PostMessageW(h as HWND, WM_REACH_CMD, 0, 0) };
        }
    }
}

struct State {
    me: HWND,
    edge: Edge,
    target: Target,
    /// The display it is on now, in device pixels.
    on: RECT,
    /// Checks left after a display change.
    settling: u32,
    dock: HWND,
    expanded: bool,
    panel_w: f32,
    yields: bool,
    fullscreen: bool,
    /// The strip the AppBar holds, in device pixels.
    reserved: RECT,
    /// Top and bottom of the display's work area.
    span: (i32, i32),
    dpi: u32,
    previous: HWND,
    events: UnboundedSender<Event>,
    rx: mpsc::Receiver<Cmd>,
    registered: bool,
    pins: Vec<(String, String)>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn run(
    edge: Edge,
    target: Target,
    hotkey: Option<(u32, u32)>,
    events: UnboundedSender<Event>,
    rx: mpsc::Receiver<Cmd>,
    slot: Arc<AtomicIsize>,
) {
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("ReachShell");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let title = wide("Reach shell");
        let me = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if me.is_null() {
            log::error!("reach: couldn't create the shell window");
            return;
        }
        if let Some((mods, vk)) = hotkey {
            if RegisterHotKey(me, HOTKEY_ID, mods | MOD_NOREPEAT, vk) == 0 {
                let _ = events.unbounded_send(Event::HotkeyTaken);
            }
        }
        add_tray(me);
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                me,
                edge,
                target,
                on: EMPTY,
                settling: 0,
                dock: std::ptr::null_mut(),
                expanded: false,
                panel_w: 312.0,
                yields: true,
                fullscreen: false,
                reserved: RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                span: (0, 0),
                dpi: 96,
                previous: std::ptr::null_mut(),
                events,
                rx,
                registered: false,
                pins: Vec::new(),
            })
        });
        // Commands sent before the window existed are waiting: pick them up.
        slot.store(me as isize, Ordering::Release);
        PostMessageW(me, WM_REACH_CMD, 0, 0);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Run `f` on the state, or None when it's busy: a shell call made while
/// handling one message can deliver another to this window re-entrantly.
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Handle a message now, or post it back to be handled once the state is free.
unsafe fn now_or_later(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, f: impl FnOnce(&mut State)) {
    if with_state(f).is_none() {
        PostMessageW(hwnd, msg, wp, lp);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_REACH_CMD => {
            now_or_later(hwnd, msg, wp, lp, |s| {
                while let Ok(cmd) = s.rx.try_recv() {
                    s.handle(cmd);
                }
            });
            0
        }
        WM_REACH_APPBAR => {
            match wp as u32 {
                ABN_POSCHANGED => now_or_later(hwnd, msg, wp, lp, |s| s.place()),
                ABN_FULLSCREENAPP => now_or_later(hwnd, msg, wp, lp, |s| {
                    s.fullscreen = lp != 0;
                    s.position();
                    let _ = s.events.unbounded_send(Event::Fullscreen(s.fullscreen));
                }),
                _ => {}
            }
            0
        }
        WM_REACH_TRAY => {
            match lp as u32 {
                WM_LBUTTONUP => now_or_later(hwnd, msg, wp, lp, |s| s.summon()),
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    // The menu runs its own message loop: show it with the
                    // state free, then act on the choice.
                    let mut pins = Vec::new();
                    with_state(|s| pins = s.pins.clone());
                    let pick = tray_menu(hwnd, &pins);
                    let cmd = match pick {
                        MENU_OPEN => Some(None),
                        // The session comes forward, not the dock.
                        n if n >= MENU_PINS => {
                            if let Some((id, _)) = pins.into_iter().nth(n - MENU_PINS) {
                                with_state(|s| {
                                    let _ = s.events.unbounded_send(Event::Connect(id));
                                });
                            }
                            None
                        }
                        MENU_SETTINGS => Some(Some(Event::OpenSettings)),
                        MENU_QUIT => {
                            with_state(|s| {
                                let _ = s.events.unbounded_send(Event::Quit);
                            });
                            None
                        }
                        _ => None,
                    };
                    if let Some(then) = cmd {
                        with_state(|s| {
                            s.summon();
                            if let Some(ev) = then {
                                let _ = s.events.unbounded_send(ev);
                            }
                        });
                    }
                }
                _ => {}
            }
            0
        }
        m if m == taskbar_created() => {
            // Explorer restarted: the tray icon and the AppBar are gone.
            add_tray(hwnd);
            now_or_later(hwnd, WM_DISPLAYCHANGE, 0, 0, |s| {
                s.registered = false;
                s.reserved = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                s.settle();
            });
            0
        }
        WM_REACH_SUMMON => {
            now_or_later(hwnd, msg, wp, lp, |s| s.summon());
            0
        }
        WM_HOTKEY if wp as i32 == HOTKEY_ID => {
            now_or_later(hwnd, msg, wp, lp, |s| s.hotkey());
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            now_or_later(hwnd, WM_DISPLAYCHANGE, 0, 0, |s| s.settle());
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_POWERBROADCAST if wp as u32 == PBT_APMRESUMEAUTOMATIC => {
            now_or_later(hwnd, WM_DISPLAYCHANGE, 0, 0, |s| s.settle());
            TRUE as LRESULT
        }
        WM_TIMER if wp == SETTLE_TIMER => {
            // Busy: the next tick looks.
            with_state(|s| {
                s.place();
                s.settling = s.settling.saturating_sub(1);
                if s.settling == 0 {
                    KillTimer(hwnd, SETTLE_TIMER);
                }
            });
            0
        }
        WM_SETTINGCHANGE if wp as u32 == SPI_SETWORKAREA => {
            now_or_later(hwnd, msg, wp, lp, |s| s.place());
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Reach is already running: ask it to open its dock, and let it take the
/// foreground this launch was given. True when one was found.
pub fn summon_running() -> bool {
    unsafe {
        let me = FindWindowW(wide("ReachShell").as_ptr(), std::ptr::null());
        if me.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(me, &mut pid);
        AllowSetForegroundWindow(pid);
        PostMessageW(me, WM_REACH_SUMMON, 0, 0) != 0
    }
}

/// Explorer's broadcast when the taskbar comes back after a restart.
fn taskbar_created() -> u32 {
    use std::sync::OnceLock;
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}

fn tray_data(me: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = me;
    nid.uID = TRAY_ID;
    nid
}

/// Reach's star in the notification area (the icon embedded in reach.exe).
fn add_tray(me: HWND) {
    let mut nid = tray_data(me);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_REACH_TRAY;
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        // winresource embeds the app icon as resource 1.
        nid.hIcon = LoadIconW(instance, 1 as _);
        if nid.hIcon.is_null() {
            nid.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
        }
    }
    for (slot, ch) in nid.szTip.iter_mut().zip("Reach".encode_utf16()) {
        *slot = ch;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
}

fn remove_tray(me: HWND) {
    let nid = tray_data(me);
    unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

/// A name as a Windows menu shows it: "&" would underline the next letter.
fn menu_text(name: &str) -> String {
    name.replace('&', "&&")
}

/// The tray's right-click menu, at the pointer. Returns the item picked.
fn tray_menu(me: HWND, pins: &[(String, String)]) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        AppendMenuW(menu, MF_STRING, MENU_OPEN, wide("Open Reach").as_ptr());
        let connect = CreatePopupMenu();
        for (i, (_, name)) in pins.iter().enumerate() {
            let label = wide(&menu_text(name));
            AppendMenuW(connect, MF_STRING, MENU_PINS + i, label.as_ptr());
        }
        // Nothing pinned: greyed, so the place to find it is still known.
        let state = if pins.is_empty() { MF_GRAYED } else { 0 };
        AppendMenuW(
            menu,
            MF_POPUP | state,
            connect as usize,
            wide("Connect").as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, wide("Settings").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, MENU_QUIT, wide("Quit Reach").as_ptr());
        let mut pt = std::mem::zeroed();
        GetCursorPos(&mut pt);
        // Without this the menu stays open when you click elsewhere.
        SetForegroundWindow(me);
        let pick = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            me,
            std::ptr::null(),
        );
        PostMessageW(me, WM_NULL, 0, 0);
        DestroyMenu(menu);
        pick.max(0) as usize
    }
}

/// The monitor plugged into a display adapter's output ("\\\\.\\DISPLAY2"), by its
/// device path.
fn monitor_id(device: &[u16]) -> String {
    const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
    let mut dd: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
    dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
    let ok =
        unsafe { EnumDisplayDevicesW(device.as_ptr(), 0, &mut dd, EDD_GET_DEVICE_INTERFACE_NAME) };
    if ok == 0 {
        return String::new();
    }
    let end = dd.DeviceID.iter().position(|c| *c == 0).unwrap_or(0);
    String::from_utf16_lossy(&dd.DeviceID[..end])
}

/// Displays, primary first, then left to right.
fn monitors() -> Vec<(HMONITOR, MONITORINFO, Display)> {
    type List = Vec<(HMONITOR, MONITORINFO, Display)>;
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = &mut *(data as *mut List);
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut info as *mut _ as *mut MONITORINFO) != 0 {
            let display = Display {
                id: monitor_id(&info.szDevice),
                primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
                left: info.monitorInfo.rcMonitor.left,
            };
            list.push((m, info.monitorInfo, display));
        }
        TRUE
    }
    let mut list: List = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(each),
            &mut list as *mut _ as LPARAM,
        );
    }
    list.sort_by_key(|(.., d)| (!d.primary, d.left));
    list
}

/// The displays connected now, main first.
pub fn displays() -> Vec<Display> {
    monitors().into_iter().map(|(.., d)| d).collect()
}

/// Whether a window is one of Reach's: the dock, its menu or a file picker.
fn ours(h: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    pid == std::process::id()
}

/// The dock's rectangle with `room` more towards the middle of the display,
/// and never off it.
fn with_room(dock: RECT, display: RECT, edge: Edge, room: i32) -> RECT {
    let mut r = dock;
    match edge {
        Edge::Left => r.right = (dock.right + room).min(display.right),
        Edge::Right => r.left = (dock.left - room).max(display.left),
    }
    r
}

fn scale(v: f32, dpi: u32) -> i32 {
    (v * dpi as f32 / 96.0).round() as i32
}

impl State {
    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Attach(h) => {
                self.dock = h as HWND;
                self.restyle();
                self.place();
                unsafe { ShowWindow(self.dock, SW_SHOWNOACTIVATE) };
            }
            Cmd::Expand(on) => {
                if self.expanded != on {
                    self.expanded = on;
                    if on {
                        // Opened by the pointer: whoever has the keyboard now
                        // gets it back, should a click here take it.
                        self.remember();
                    }
                    self.position();
                    if !on {
                        self.give_back();
                    }
                }
            }
            Cmd::Yield(on) => {
                if self.yields != on {
                    self.yields = on;
                    self.position();
                }
            }
            Cmd::Width(w) => {
                if (self.panel_w - w).abs() > 0.5 {
                    self.panel_w = w;
                    if self.expanded {
                        self.position();
                    }
                }
            }
            Cmd::Started(pid) => unsafe {
                AllowSetForegroundWindow(pid);
            },
            Cmd::Activate(pid) => unsafe {
                if let Some(w) = main_window_of(pid) {
                    if IsIconic(w) != 0 {
                        ShowWindow(w, SW_RESTORE);
                    }
                    SetForegroundWindow(w);
                }
            },
            Cmd::Focus => self.take_focus(),
            Cmd::Pins(pins) => self.pins = pins,
            Cmd::Menu(h, beside) => self.show_menu(h as HWND, beside),
            Cmd::Place(edge, target) => {
                // A new edge is a new AppBar: give the old strip back first.
                self.unregister();
                self.reserved = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                self.edge = edge;
                self.target = target;
                self.place();
            }
            Cmd::Hotkey(key) => unsafe {
                UnregisterHotKey(self.me, HOTKEY_ID);
                if let Some((mods, vk)) = key {
                    if RegisterHotKey(self.me, HOTKEY_ID, mods | MOD_NOREPEAT, vk) == 0 {
                        let _ = self.events.unbounded_send(Event::HotkeyTaken);
                    }
                }
            },
            Cmd::Quit => unsafe {
                remove_tray(self.me);
                self.unregister();
                UnregisterHotKey(self.me, HOTKEY_ID);
                DestroyWindow(self.me);
                PostQuitMessage(0);
            },
        }
    }

    /// The dock as a borderless tool window: no taskbar button, no Alt+Tab
    /// entry, square corners against the screen edge.
    fn restyle(&self) {
        if self.dock.is_null() {
            return;
        }
        unsafe {
            let ex = GetWindowLongPtrW(self.dock, GWL_EXSTYLE) as u32;
            let keep = ex & WS_EX_NOREDIRECTIONBITMAP;
            SetWindowLongPtrW(
                self.dock,
                GWL_STYLE,
                (WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS) as isize,
            );
            SetWindowLongPtrW(
                self.dock,
                GWL_EXSTYLE,
                (keep | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize,
            );
            let pref = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                self.dock,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as *const _,
                std::mem::size_of_val(&pref) as u32,
            );
            SetWindowPos(
                self.dock,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    fn appbar(&self) -> APPBARDATA {
        let mut abd: APPBARDATA = unsafe { std::mem::zeroed() };
        abd.cbSize = std::mem::size_of::<APPBARDATA>() as u32;
        abd.hWnd = self.me;
        abd.uCallbackMessage = WM_REACH_APPBAR;
        abd.uEdge = match self.edge {
            Edge::Left => ABE_LEFT,
            Edge::Right => ABE_RIGHT,
        };
        abd
    }

    fn unregister(&mut self) {
        if self.registered {
            let mut abd = self.appbar();
            unsafe { SHAppBarMessage(ABM_REMOVE, &mut abd) };
            self.registered = false;
        }
    }

    /// Displays changed: place the dock now, and keep checking while Windows
    /// finishes moving things about.
    fn settle(&mut self) {
        self.settling = SETTLE_CHECKS;
        unsafe { SetTimer(self.me, SETTLE_TIMER, SETTLE_MS, None) };
        self.place();
    }

    /// Reserve the rail's strip on the chosen display and move the dock
    /// onto it. A display that's gone falls back to the primary one.
    fn place(&mut self) {
        let mons = monitors();
        let list: Vec<Display> = mons.iter().map(|(.., d)| d.clone()).collect();
        if let Some(id) = self.target.learn(&list) {
            self.target.id = Some(id.clone());
            let _ = self.events.unbounded_send(Event::Display(id));
        }
        let Some((hmon, info, _)) = mons.get(self.target.choose(&list)).cloned() else {
            return;
        };
        if !same(info.rcMonitor, self.on) {
            // Another display, or this one changed: a strip of its own there.
            self.unregister();
            self.reserved = EMPTY;
            self.on = info.rcMonitor;
            // The AppBar's window sits on its display, so Windows reports
            // fullscreen apps on that one.
            unsafe {
                SetWindowPos(
                    self.me,
                    std::ptr::null_mut(),
                    self.on.left,
                    self.on.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
        self.dpi = dx.max(96);
        let rail = scale(RAIL_W, self.dpi);
        let mut abd = self.appbar();
        if !self.registered {
            unsafe { SHAppBarMessage(ABM_NEW, &mut abd) };
            self.registered = true;
        }
        let m = info.rcMonitor;
        abd.rc = m;
        match self.edge {
            Edge::Left => abd.rc.right = m.left + rail,
            Edge::Right => abd.rc.left = m.right - rail,
        }
        unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut abd) };
        // The shell may push the strip inward (another bar on this edge);
        // keep the rail's width from wherever it landed.
        match self.edge {
            Edge::Left => abd.rc.right = abd.rc.left + rail,
            Edge::Right => abd.rc.left = abd.rc.right - rail,
        }
        // Setting the same strip again changes the work area again, which
        // tells every app (and this one) to re-place: only set a new one.
        if !same(abd.rc, self.reserved) {
            unsafe { SHAppBarMessage(ABM_SETPOS, &mut abd) };
        }
        self.reserved = abd.rc;
        // Top and bottom from the work area, so the dock stops at the taskbar.
        let mut fresh: MONITORINFO = unsafe { std::mem::zeroed() };
        fresh.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let work = if unsafe { GetMonitorInfoW(hmon, &mut fresh) } != 0 {
            fresh.rcWork
        } else {
            info.rcWork
        };
        self.span = (
            work.top.max(self.reserved.top),
            work.bottom.min(self.reserved.bottom),
        );
        self.position();
    }

    fn position(&self) {
        if self.dock.is_null() || self.reserved.right == self.reserved.left {
            return;
        }
        self.set_keyless(!self.expanded);
        let w = if self.expanded {
            scale(self.panel_w, self.dpi)
        } else {
            self.reserved.right - self.reserved.left
        };
        let x = match self.edge {
            Edge::Left => self.reserved.left,
            Edge::Right => self.reserved.right - w,
        };
        let (top, bottom) = self.span;
        // Behind a fullscreen session, unless the shortcut asked for it.
        let behind = self.yields && self.fullscreen && !self.expanded;
        let z = if behind { HWND_BOTTOM } else { HWND_TOPMOST };
        unsafe {
            // Windows minimizes what was on a display that went away.
            if IsIconic(self.dock) != 0 || IsWindowVisible(self.dock) == 0 {
                ShowWindow(self.dock, SW_SHOWNOACTIVATE);
            }
            if behind {
                SetWindowPos(
                    self.dock,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            SetWindowPos(
                self.dock,
                z,
                x,
                top,
                w,
                (bottom - top).max(1),
                SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    }

    /// Show the app menu's window over the dock and the desktop beside it,
    /// inside the display, and give it the keyboard.
    fn show_menu(&mut self, menu: HWND, beside: f32) {
        if self.dock.is_null() || !self.expanded {
            return;
        }
        self.remember();
        let mut r = EMPTY;
        unsafe {
            GetWindowRect(self.dock, &mut r);
            let r = with_room(r, self.on, self.edge, scale(beside, self.dpi));
            let keep = GetWindowLongPtrW(menu, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP;
            SetWindowLongPtrW(
                menu,
                GWL_STYLE,
                (WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS) as isize,
            );
            SetWindowLongPtrW(
                menu,
                GWL_EXSTYLE,
                (keep | WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize,
            );
            // The dock's own: always above it, and when it closes the dock
            // has the keyboard again.
            SetWindowLongPtrW(menu, GWLP_HWNDPARENT, self.dock as isize);
            let pref = DWMWCP_DONOTROUND;
            DwmSetWindowAttribute(
                menu,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as *const _,
                std::mem::size_of_val(&pref) as u32,
            );
            // Onto the display first: crossing to another scale resizes it,
            // and the size after that is the one that stays.
            SetWindowPos(
                menu,
                std::ptr::null_mut(),
                r.left,
                r.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
            SetWindowPos(
                menu,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
            );
            SetForegroundWindow(menu);
        }
    }

    /// Folded: if the dock still has the keyboard, the app that had it before
    /// gets it back (the desktop, when that app is gone).
    fn give_back(&mut self) {
        let previous = std::mem::replace(&mut self.previous, std::ptr::null_mut());
        unsafe {
            if !ours(GetForegroundWindow()) {
                return;
            }
            let to = if !previous.is_null() && IsWindow(previous) != 0 {
                previous
            } else {
                GetShellWindow()
            };
            SetForegroundWindow(to);
        }
    }

    /// Folded, the rail takes no keyboard, not even from a click.
    fn set_keyless(&self, on: bool) {
        unsafe {
            let ex = GetWindowLongPtrW(self.dock, GWL_EXSTYLE) as u32;
            let want = if on {
                ex | WS_EX_NOACTIVATE
            } else {
                ex & !WS_EX_NOACTIVATE
            };
            if want != ex {
                SetWindowLongPtrW(self.dock, GWL_EXSTYLE, want as isize);
            }
        }
    }

    /// The global shortcut opens the dock, and folds it again.
    fn hotkey(&mut self) {
        if self.expanded {
            let _ = self.events.unbounded_send(Event::Toggle);
        } else {
            self.summon();
        }
    }

    /// Open the dock and take the keyboard.
    fn summon(&mut self) {
        if self.dock.is_null() {
            return;
        }
        self.expanded = true;
        self.place();
        self.take_focus();
        let _ = self.events.unbounded_send(Event::Hotkey);
    }

    /// Take the keyboard, remembering who had it.
    fn take_focus(&mut self) {
        if self.dock.is_null() {
            return;
        }
        self.remember();
        unsafe { SetForegroundWindow(self.dock) };
    }

    fn remember(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        if !ours(fg) {
            self.previous = fg;
        }
    }
}

/// The visible, titled top-level window a process owns.
fn main_window_of(pid: u32) -> Option<HWND> {
    struct Find {
        pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn each(w: HWND, data: LPARAM) -> BOOL {
        let f = &mut *(data as *mut Find);
        let mut owner = 0u32;
        GetWindowThreadProcessId(w, &mut owner);
        if owner == f.pid
            && IsWindowVisible(w) != 0
            && GetWindowTextLengthW(w) > 0
            && GetWindow(w, GW_OWNER).is_null()
        {
            f.found = w;
            return 0;
        }
        TRUE
    }
    let mut f = Find {
        pid,
        found: std::ptr::null_mut(),
    };
    unsafe { EnumWindows(Some(each), &mut f as *mut _ as LPARAM) };
    (!f.found.is_null()).then_some(f.found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, right: i32) -> RECT {
        RECT {
            left,
            top: 0,
            right,
            bottom: 1040,
        }
    }

    #[test]
    fn the_menus_window_grows_inward_and_stays_on_the_display() {
        // A second display, to the left of the main one.
        let display = rect(-1920, 0);
        let span = |r: RECT| (r.left, r.right);
        let right = with_room(rect(-312, 0), display, Edge::Right, 700);
        assert_eq!(span(right), (-1012, 0));
        let left = with_room(rect(-1920, -1608), display, Edge::Left, 700);
        assert_eq!(span(left), (-1920, -908));
        let small = with_room(rect(-312, 0), display, Edge::Right, 5000);
        assert_eq!(span(small), (-1920, 0));
    }

    #[test]
    fn ampersands_in_a_name_are_shown() {
        assert_eq!(menu_text("R&D"), "R&&D");
    }
}
