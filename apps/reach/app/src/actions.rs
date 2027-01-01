//! Reach's key bindings. The shared controls answer to the family's
//! `orbit::` actions; Reach binds keys to them the way Moon does, and any of
//! them can be overridden by name in `settings.toml`.

use gpui::{actions, App};
use std::collections::BTreeMap;
pub use univrs_ui::actions::*;
use univrs_ui::keys::Binding;

actions!(reach, [Quit, NewConnection, OpenSettings, AppMenu]);

macro_rules! b {
    ($name:literal, $action:ident, $mac:literal, $win:literal) => {
        ($name, || Box::new($action), $mac, $win, None)
    };
    ($name:literal, $action:ident, $mac:literal, $win:literal, $ctx:literal) => {
        ($name, || Box::new($action), $mac, $win, Some($ctx))
    };
}

pub fn defaults() -> Vec<Binding> {
    vec![
        // the dock
        b!("dismiss", Dismiss, "escape", "escape", "Dock"),
        b!("confirm", Confirm, "enter", "enter", "Dock"),
        b!("select_next", SelectNext, "down", "down", "Dock"),
        b!("select_previous", SelectPrevious, "up", "up", "Dock"),
        b!("new_connection", NewConnection, "cmd-n", "ctrl-n", "Dock"),
        b!("open_settings", OpenSettings, "cmd-,", "ctrl-,", "Dock"),
        b!("app_menu", AppMenu, "f10", "f10", "Dock"),
        // menus and the editors (shared with Orbit and Moon)
        b!("overlay_dismiss", Dismiss, "escape", "escape", "Overlay"),
        b!("overlay_confirm", Confirm, "enter", "enter", "Overlay"),
        b!("overlay_next", SelectNext, "down", "down", "Overlay"),
        b!("overlay_previous", SelectPrevious, "up", "up", "Overlay"),
        b!("focus_next_field", FocusNextField, "tab", "tab", "Overlay"),
        b!(
            "focus_previous_field",
            FocusPreviousField,
            "shift-tab",
            "shift-tab",
            "Overlay"
        ),
        b!(
            "submit_form",
            SubmitForm,
            "cmd-enter",
            "ctrl-enter",
            "Overlay"
        ),
        // text fields (shared with Orbit and Moon)
        b!(
            "input_backspace",
            Backspace,
            "backspace",
            "backspace",
            "TextInput"
        ),
        b!("input_delete", Delete, "delete", "delete", "TextInput"),
        b!(
            "input_delete_word",
            DeleteWordLeft,
            "alt-backspace",
            "ctrl-backspace",
            "TextInput"
        ),
        b!(
            "input_delete_start",
            DeleteToStart,
            "cmd-backspace",
            "ctrl-shift-backspace",
            "TextInput"
        ),
        b!("input_left", Left, "left", "left", "TextInput"),
        b!("input_right", Right, "right", "right", "TextInput"),
        b!(
            "input_word_left",
            WordLeft,
            "alt-left",
            "ctrl-left",
            "TextInput"
        ),
        b!(
            "input_word_right",
            WordRight,
            "alt-right",
            "ctrl-right",
            "TextInput"
        ),
        b!(
            "input_select_left",
            SelectLeft,
            "shift-left",
            "shift-left",
            "TextInput"
        ),
        b!(
            "input_select_right",
            SelectRight,
            "shift-right",
            "shift-right",
            "TextInput"
        ),
        b!("input_home", Home, "cmd-left", "home", "TextInput"),
        b!("input_end", End, "cmd-right", "end", "TextInput"),
        b!(
            "input_select_all",
            SelectAll,
            "cmd-a",
            "ctrl-a",
            "TextInput"
        ),
        b!("input_copy", Copy, "cmd-c", "ctrl-c", "TextInput"),
        b!("input_paste", Paste, "cmd-v", "ctrl-v", "TextInput"),
        b!("input_cut", Cut, "cmd-x", "ctrl-x", "TextInput"),
        b!(
            "input_select_word_left",
            SelectWordLeft,
            "alt-shift-left",
            "ctrl-shift-left",
            "TextInput"
        ),
        b!(
            "input_select_word_right",
            SelectWordRight,
            "alt-shift-right",
            "ctrl-shift-right",
            "TextInput"
        ),
        b!(
            "input_select_home",
            SelectHome,
            "cmd-shift-left",
            "shift-home",
            "TextInput"
        ),
        b!(
            "input_select_end",
            SelectEnd,
            "cmd-shift-right",
            "shift-end",
            "TextInput"
        ),
    ]
}

pub fn bind_keys(cx: &mut App, overrides: &BTreeMap<String, String>) {
    univrs_ui::keys::bind(cx, &defaults(), overrides);
}

/// Shortcut label for a named binding, respecting overrides.
pub fn shortcut_for(name: &str, overrides: &BTreeMap<String, String>) -> Option<String> {
    univrs_ui::keys::shortcut_for(&defaults(), name, overrides)
}
