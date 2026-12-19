//! System-wide player shortcuts: the keyboard's media keys, and Ctrl+Alt+Shift
//! combinations that work while another app is in front. Both can be
//! switched off in Settings (another app may want the media keys).

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

use crate::player::Command;
use crate::AppState;

pub const KEY: &str = "shortcuts";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub media_keys: bool,
    pub global: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { media_keys: true, global: true }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(flatten)]
    pub settings: Settings,
    /// Shortcuts another app already holds.
    pub unavailable: Vec<String>,
}

#[derive(Clone, Copy)]
enum Action {
    PlayPause,
    Next,
    Previous,
    Stop,
    VolumeUp,
    VolumeDown,
}

fn media() -> Vec<(Shortcut, Action, &'static str)> {
    vec![
        (Shortcut::new(None, Code::MediaPlayPause), Action::PlayPause, "Play/Pause key"),
        (Shortcut::new(None, Code::MediaTrackNext), Action::Next, "Next track key"),
        (Shortcut::new(None, Code::MediaTrackPrevious), Action::Previous, "Previous track key"),
        (Shortcut::new(None, Code::MediaStop), Action::Stop, "Stop key"),
    ]
}

fn global() -> Vec<(Shortcut, Action, &'static str)> {
    // Ctrl+Alt+arrows switch workspaces on many Linux desktops (KDE too).
    let m = Some(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SHIFT);
    vec![
        (Shortcut::new(m, Code::Space), Action::PlayPause, "Ctrl+Alt+Shift+Space"),
        (Shortcut::new(m, Code::ArrowRight), Action::Next, "Ctrl+Alt+Shift+Right"),
        (Shortcut::new(m, Code::ArrowLeft), Action::Previous, "Ctrl+Alt+Shift+Left"),
        (Shortcut::new(m, Code::ArrowUp), Action::VolumeUp, "Ctrl+Alt+Shift+Up"),
        (Shortcut::new(m, Code::ArrowDown), Action::VolumeDown, "Ctrl+Alt+Shift+Down"),
    ]
}

fn run(app: &AppHandle, action: Action) {
    let state = app.state::<AppState>();
    let player = &state.player;
    match action {
        Action::PlayPause => player.send(Command::TogglePause),
        Action::Next => player.send(Command::Next),
        Action::Previous => player.send(Command::Previous),
        Action::Stop => {
            if player.state().playing {
                player.send(Command::TogglePause);
            }
        }
        Action::VolumeUp | Action::VolumeDown => {
            let v = player.state().volume;
            let step = if matches!(action, Action::VolumeUp) { 0.05 } else { -0.05 };
            player.send(Command::Volume((v + step).clamp(0.0, 1.0)));
        }
    }
}

pub fn load(app: &AppHandle) -> Settings {
    app.state::<AppState>().library.lock().setting(KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

/// Registers the shortcuts the settings ask for; returns the ones another
/// app already holds.
pub fn apply(app: &AppHandle, s: &Settings) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let mut wanted = vec![];
    if s.media_keys {
        wanted.extend(media());
    }
    if s.global {
        wanted.extend(global());
    }
    let mut unavailable = vec![];
    for (shortcut, action, label) in wanted {
        let handle = app.clone();
        let r = gs.on_shortcut(shortcut, move |_app, _sc, e| {
            if e.state() == ShortcutState::Pressed {
                run(&handle, action);
            }
        });
        if let Err(e) = r {
            log::info!("shortcut {label} unavailable: {e}");
            unavailable.push(label.to_string());
        }
    }
    unavailable
}
