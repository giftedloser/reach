// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// Elsewhere Reach builds only its library, settings and launch code (and their
// tests), so the parts only the Windows app calls go unused.
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

//! Reach: the Windows Remote Desktop dock, part of Univrs. Orbit is the
//! terminal, Moon the editor, Reach the dock that's always on the edge.

#[cfg(windows)]
mod actions;
#[cfg(windows)]
mod assets;
#[cfg(windows)]
mod autostart;
mod displays;
#[cfg(windows)]
mod dock;
mod launch;
mod library;
mod rdpfile;
mod settings;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod state;
mod vault;

#[cfg(not(windows))]
fn main() {
    eprintln!("Reach docks Windows Remote Desktop sessions and runs on Windows only.");
}

#[cfg(windows)]
pub struct ShellHandle(pub shell::Shell);
#[cfg(windows)]
impl gpui::Global for ShellHandle {}

/// Give the screen edge back and end. Deferred, so it runs once whatever
/// asked (a click in the dock's own window, the tray) has let go of it.
#[cfg(windows)]
pub fn quit(cx: &mut gpui::App) {
    cx.defer(|cx| {
        cx.global::<ShellHandle>().0.quit();
        cx.quit();
    });
}

/// Reach's settings and themes apply as they change, watched rather than
/// polled.
#[cfg(windows)]
fn watch_config(cx: &mut gpui::App) {
    use futures::StreamExt;
    use notify::Watcher as _;
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
    let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if res.is_ok_and(|e| !e.kind.is_access()) {
            let _ = tx.unbounded_send(());
        }
    });
    let Ok(mut watcher) = watcher else { return };
    let _ = std::fs::create_dir_all(settings::config_dir());
    for dir in [settings::config_dir(), settings::themes_dir()]
        .into_iter()
        .filter(|d| d.is_dir())
    {
        let _ = watcher.watch(&dir, notify::RecursiveMode::NonRecursive);
    }
    cx.spawn(async move |cx| {
        // The watcher lives as long as this task.
        let _watcher = watcher;
        let mut seen = state::stamp();
        while rx.next().await.is_some() {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(250))
                .await;
            while let Ok(()) = rx.try_recv() {}
            // Orbit writes its session beside its settings; only the files
            // that decide the look are worth a reload.
            let now = state::stamp();
            if now == seen {
                continue;
            }
            seen = now;
            if cx.update(reload).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// Take up changed files, and pass on what the keys and the shell keep a
/// copy of.
#[cfg(windows)]
fn reload(cx: &mut gpui::App) {
    use shell::Cmd;
    let old = cx.global::<state::AppState>().settings.clone();
    state::AppState::reload(cx);
    let new = cx.global::<state::AppState>().settings.clone();
    if new.keybindings != old.keybindings {
        actions::bind_keys(cx, &new.keybindings);
    }
    let shell = &cx.global::<ShellHandle>().0;
    if new.hotkey != old.hotkey {
        shell.send(Cmd::Hotkey(settings::parse_hotkey(&new.hotkey)));
    }
    if new.edge != old.edge || new.monitor != old.monitor || new.display != old.display {
        shell.send(Cmd::Place(new.edge, new.target()));
    }
    if new.panel_width != old.panel_width {
        shell.send(Cmd::Width(new.panel_width));
    }
    if new.yield_to_fullscreen != old.yield_to_fullscreen {
        shell.send(Cmd::Yield(new.yield_to_fullscreen));
    }
}

#[cfg(windows)]
fn still() -> bool {
    std::env::var_os("REACH_SNAPSHOT").is_some()
}

/// One Reach per sign-in: a second launch steps aside.
#[cfg(windows)]
fn first_instance() -> bool {
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexW,
    };
    // A test copy with its own config runs beside the real one.
    let name: Vec<u16> = match std::env::var("REACH_CONFIG_DIR") {
        Ok(dir) => format!("Local\\dev.loserlabs.Reach.{}", dir.replace('\\', "/")),
        Err(_) => "Local\\dev.loserlabs.Reach".into(),
    }
    .encode_utf16()
    .chain(Some(0))
    .collect();
    // Held for the life of the process; Windows releases it on exit.
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    !h.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS
}

/// Lets an installer that closes Reach to update it open it again. Only
/// then: not after a crash, a hang or a restart of Windows, where Start with
/// Windows decides.
#[cfg(windows)]
fn reopen_after_update() {
    use windows_sys::Win32::System::Recovery::{
        RegisterApplicationRestart, RESTART_NO_CRASH, RESTART_NO_HANG, RESTART_NO_REBOOT,
    };
    // SAFETY: no command line is passed, which is allowed.
    let result = unsafe {
        RegisterApplicationRestart(
            std::ptr::null(),
            RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT,
        )
    };
    if result < 0 {
        eprintln!("reach: won't reopen after an update ({result:#x})");
    }
}

#[cfg(windows)]
fn main() {
    use dock::Dock;
    use gpui::{
        point, px, size, App, AppContext, Application, Bounds, TitlebarOptions,
        WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowKind, WindowOptions,
    };
    use state::AppState;
    use std::borrow::Cow;
    use univrs_ui::UiHost;

    if !first_instance() {
        // Already running (Start, the installer, a second click): bring that
        // dock forward instead.
        shell::summon_running();
        return;
    }
    reopen_after_update();
    if std::env::var_os("REACH_CONFIG_DIR").is_none() {
        launch::sweep_files();
    }
    let app = Application::new().with_assets(assets::Assets);
    app.run(move |cx: &mut App| {
        let fonts: Vec<Cow<'static, [u8]>> =
            assets::FONTS.iter().map(|f| Cow::Borrowed(*f)).collect();
        if let Err(e) = cx.text_system().add_fonts(fonts) {
            eprintln!("reach: failed to load bundled fonts: {e}");
        }
        let mut state = AppState::load();
        let (library, lib_err) = library::Library::load();
        state.problems.extend(lib_err);
        let s = state.settings.clone();
        cx.set_global(state);
        cx.set_global(library);
        fn font(cx: &App, pick: fn(&settings::Settings) -> &String) -> gpui::SharedString {
            pick(&cx.global::<AppState>().settings).clone().into()
        }
        univrs_ui::install(
            cx,
            UiHost {
                palette: |cx| cx.global::<AppState>().palette.clone(),
                ui_font: |cx| font(cx, |s| &s.ui_font),
                mono_font: |cx| font(cx, |s| &s.mono_font),
                display_font: |cx| font(cx, |s| &s.display_font),
                shortcut: |cx, binding| {
                    actions::shortcut_for(binding, &cx.global::<AppState>().settings.keybindings)
                },
                still,
            },
        );
        actions::bind_keys(cx, &s.keybindings);

        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let hotkey = settings::parse_hotkey(&s.hotkey);
        let shell = shell::Shell::start(s.edge, s.target(), hotkey, tx.clone());
        if hotkey.is_none() {
            let _ = tx.unbounded_send(shell::Event::HotkeyTaken);
        }
        shell.send(shell::Cmd::Width(s.panel_width));
        shell.send(shell::Cmd::Yield(s.yield_to_fullscreen));
        cx.set_global(ShellHandle(shell));

        cx.on_action(|_: &actions::Quit, cx| quit(cx));
        watch_config(cx);

        // A small window to start; the shell restyles it and moves it onto
        // the edge before showing it.
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(0.), px(0.)),
                size(px(shell::RAIL_W), px(600.)),
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("Reach".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            focus: false,
            show: false,
            kind: WindowKind::Normal,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Opaque,
            window_decorations: Some(WindowDecorations::Server),
            app_id: Some("dev.loserlabs.Reach".into()),
            ..Default::default()
        };
        let handle = match cx.open_window(options, |window, cx| {
            if let Ok(h) = raw_window_handle::HasWindowHandle::window_handle(&*window) {
                if let raw_window_handle::RawWindowHandle::Win32(w) = h.as_raw() {
                    cx.global::<ShellHandle>()
                        .0
                        .send(shell::Cmd::Attach(w.hwnd.get()));
                }
            }
            cx.new(|cx| Dock::new(window, cx))
        }) {
            Ok(h) => h,
            Err(e) => {
                eprintln!("reach: failed to open the dock: {e}");
                cx.global::<ShellHandle>().0.quit();
                cx.quit();
                return;
            }
        };
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.global::<ShellHandle>().0.quit();
                cx.quit();
            }
        })
        .detach();

        // The shell's news (the shortcut, fullscreen) reaches the dock here.
        cx.spawn(async move |cx| {
            use futures::StreamExt;
            while let Some(ev) = rx.next().await {
                let ok = handle.update(cx, |dock, window, cx| dock.on_shell(ev, window, cx));
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    });
}
