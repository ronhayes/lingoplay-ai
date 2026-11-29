//! Global keyboard shortcuts:
//! - User-configured snapshot shortcut: brings the app forward and translates the whole picture.
//! - Built-in in-game quick shortcuts: Alt+F8 toggles overlays, Alt+F9 toggles "Hide English" cover box.

use std::sync::atomic::{AtomicIsize, Ordering};

use tauri::{AppHandle, Emitter, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

/// The window in front when the shortcut was pressed (the game's): where closing the picture returns.
static BEFORE: AtomicIsize = AtomicIsize::new(0);

const QUICK_OVERLAYS: &str = "Alt+F8";
const QUICK_COVER: &str = "Alt+F9";

fn register_quick<R: Runtime>(app: &AppHandle<R>) {
    let gs = app.global_shortcut();
    for k in [QUICK_OVERLAYS, QUICK_COVER] {
        if let Ok(sc) = k.parse::<Shortcut>() {
            let _ = gs.register(sc);
        }
    }
}

pub fn plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                if QUICK_OVERLAYS.parse::<Shortcut>().ok().as_ref() == Some(shortcut) {
                    let _ = app.emit_to("main", "quick-hotkey", "overlays");
                } else if QUICK_COVER.parse::<Shortcut>().ok().as_ref() == Some(shortcut) {
                    let _ = app.emit_to("main", "quick-hotkey", "cover");
                } else {
                    pressed(app);
                }
            }
        })
        .build()
}

fn pressed<R: Runtime>(app: &AppHandle<R>) {
    let Some(w) = app.get_webview_window("main") else { return };
    // (pressed again with the app in front: the window closes the picture if one is up)
    let ours = w.is_focused().unwrap_or(false);
    if !ours {
        BEFORE.store(crate::capture::foreground_window(), Ordering::Relaxed);
    }
    let _ = w.unminimize();
    let _ = w.show();
    let _ = w.set_focus();
    let _ = app.emit_to("main", "snap-hotkey", ours);
}

/// Use `keys` ("Control+Shift+KeyS", "F8", "" = none) as the snapshot shortcut, keeping built-in quick shortcuts.
pub fn set<R: Runtime>(app: &AppHandle<R>, keys: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    if keys.is_empty() {
        // drop only the snapshot shortcut, keep the quick ones
        let _ = gs.unregister_all();
        register_quick(app);
        return Ok(());
    }
    let sc: Shortcut = keys.parse().map_err(|e| format!("{e}"))?;
    // Alt+F8 / Alt+F9 are the built-in quick shortcuts (overlay / back to game): don't let
    // the snapshot shortcut steal them, or both would stop working.
    if sc == "Alt+F8".parse().unwrap() || sc == "Alt+F9".parse().unwrap() {
        return Err("these keys are reserved for the quick shortcuts (overlay / back to game)".into());
    }
    let _ = gs.unregister_all();
    register_quick(app);
    gs.register(sc).map_err(|e| format!("{e} (another app may use these keys)"))
}

/// Back to the window that was in front when the shortcut was pressed.
pub fn back() {
    let h = BEFORE.swap(0, Ordering::Relaxed);
    if h == 0 {
        return;
    }
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SetForegroundWindow};
        let hwnd = HWND(h as *mut _);
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use tauri_plugin_global_shortcut::Shortcut;

    #[test]
    fn the_windows_key_names_are_shortcuts() {
        for keys in ["F8", "Alt+F8", "Alt+F9", "Control+Shift+KeyS", "Alt+Digit1", "Control+Alt+F12", "Shift+Space", "Super+KeyT", "Control+Numpad5"] {
            assert!(keys.parse::<Shortcut>().is_ok(), "{keys}");
        }
    }
}
