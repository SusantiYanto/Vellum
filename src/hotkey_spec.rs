use crate::config::{ShortcutsConfig, WallpaperShortcut};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HotkeyAction {
    NextWallpaper,
    PrevWallpaper,
    RandomWallpaper,
    TogglePause,
    ToggleMute,
    OpenSettings,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 6] = [
        HotkeyAction::NextWallpaper,
        HotkeyAction::PrevWallpaper,
        HotkeyAction::RandomWallpaper,
        HotkeyAction::TogglePause,
        HotkeyAction::ToggleMute,
        HotkeyAction::OpenSettings,
    ];

    pub fn get<'a>(&self, cfg: &'a ShortcutsConfig) -> &'a str {
        match self {
            HotkeyAction::NextWallpaper => &cfg.next_wallpaper,
            HotkeyAction::PrevWallpaper => &cfg.prev_wallpaper,
            HotkeyAction::RandomWallpaper => &cfg.random_wallpaper,
            HotkeyAction::TogglePause => &cfg.toggle_pause,
            HotkeyAction::ToggleMute => &cfg.toggle_mute,
            HotkeyAction::OpenSettings => &cfg.open_settings,
        }
    }

    pub fn set(&self, cfg: &mut ShortcutsConfig, value: String) {
        match self {
            HotkeyAction::NextWallpaper => cfg.next_wallpaper = value,
            HotkeyAction::PrevWallpaper => cfg.prev_wallpaper = value,
            HotkeyAction::RandomWallpaper => cfg.random_wallpaper = value,
            HotkeyAction::TogglePause => cfg.toggle_pause = value,
            HotkeyAction::ToggleMute => cfg.toggle_mute = value,
            HotkeyAction::OpenSettings => cfg.open_settings = value,
        }
    }
}

/// Parse strings like `"Ctrl+Alt+Right"`, `"Ctrl+Shift+F1"`, `"Alt+Space"` into a `HotKey`.
pub fn parse_hotkey(spec: &str) -> Result<HotKey, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Empty shortcut".to_string());
    }
    let mut mods = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "alt" => mods |= Modifiers::ALT,
            "shift" => mods |= Modifiers::SHIFT,
            "super" | "win" | "meta" | "cmd" => mods |= Modifiers::SUPER,
            other => {
                if key_code.is_some() {
                    return Err(format!("Multiple keys in shortcut: {spec}"));
                }
                key_code = Some(parse_key_code(other)?);
            }
        }
    }

    let code = key_code.ok_or_else(|| format!("No key specified in shortcut: {spec}"))?;
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Ok(HotKey::new(mods_opt, code))
}

fn parse_key_code(name: &str) -> Result<Code, String> {
    let code = match name {
        "a" => Code::KeyA,
        "b" => Code::KeyB,
        "c" => Code::KeyC,
        "d" => Code::KeyD,
        "e" => Code::KeyE,
        "f" => Code::KeyF,
        "g" => Code::KeyG,
        "h" => Code::KeyH,
        "i" => Code::KeyI,
        "j" => Code::KeyJ,
        "k" => Code::KeyK,
        "l" => Code::KeyL,
        "m" => Code::KeyM,
        "n" => Code::KeyN,
        "o" => Code::KeyO,
        "p" => Code::KeyP,
        "q" => Code::KeyQ,
        "r" => Code::KeyR,
        "s" => Code::KeyS,
        "t" => Code::KeyT,
        "u" => Code::KeyU,
        "v" => Code::KeyV,
        "w" => Code::KeyW,
        "x" => Code::KeyX,
        "y" => Code::KeyY,
        "z" => Code::KeyZ,
        "0" | "digit0" => Code::Digit0,
        "1" | "digit1" => Code::Digit1,
        "2" | "digit2" => Code::Digit2,
        "3" | "digit3" => Code::Digit3,
        "4" | "digit4" => Code::Digit4,
        "5" | "digit5" => Code::Digit5,
        "6" | "digit6" => Code::Digit6,
        "7" | "digit7" => Code::Digit7,
        "8" | "digit8" => Code::Digit8,
        "9" | "digit9" => Code::Digit9,
        "right" | "arrowright" => Code::ArrowRight,
        "left" | "arrowleft" => Code::ArrowLeft,
        "up" | "arrowup" => Code::ArrowUp,
        "down" | "arrowdown" => Code::ArrowDown,
        "space" => Code::Space,
        "enter" | "return" => Code::Enter,
        "tab" => Code::Tab,
        "backspace" => Code::Backspace,
        "delete" | "del" => Code::Delete,
        "insert" | "ins" => Code::Insert,
        "home" => Code::Home,
        "end" => Code::End,
        "pageup" | "pgup" => Code::PageUp,
        "pagedown" | "pgdn" => Code::PageDown,
        "f1" => Code::F1,
        "f2" => Code::F2,
        "f3" => Code::F3,
        "f4" => Code::F4,
        "f5" => Code::F5,
        "f6" => Code::F6,
        "f7" => Code::F7,
        "f8" => Code::F8,
        "f9" => Code::F9,
        "f10" => Code::F10,
        "f11" => Code::F11,
        "f12" => Code::F12,
        "minus" | "-" => Code::Minus,
        "equal" | "=" | "plus" => Code::Equal,
        "bracketleft" | "[" => Code::BracketLeft,
        "bracketright" | "]" => Code::BracketRight,
        "semicolon" | ";" => Code::Semicolon,
        "comma" | "," => Code::Comma,
        "period" | "." => Code::Period,
        "slash" | "/" => Code::Slash,
        "backslash" | "\\" => Code::Backslash,
        "backquote" | "`" => Code::Backquote,
        _ => return Err(format!("Unsupported key: {name}")),
    };
    Ok(code)
}

/// Detect internal duplicate shortcuts across configured global actions.
pub fn find_internal_conflicts(cfg: &ShortcutsConfig) -> Vec<(HotkeyAction, String)> {
    let mut seen: HashMap<u32, HotkeyAction> = HashMap::new();
    let mut conflicts = Vec::new();
    for action in HotkeyAction::ALL {
        let spec = action.get(cfg);
        if let Ok(hk) = parse_hotkey(spec) {
            if let Some(prev) = seen.get(&hk.id()) {
                conflicts.push((action, format!("{spec} duplicates {:?}", prev)));
            } else {
                seen.insert(hk.id(), action);
            }
        } else if !spec.trim().is_empty() {
            conflicts.push((action, format!("Invalid shortcut: {spec}")));
        }
    }
    conflicts
}

/// Detect conflicts for per-wallpaper shortcuts against global shortcuts or each other.
pub fn find_wallpaper_shortcut_conflicts(
    global: &ShortcutsConfig,
    wallpapers: &[WallpaperShortcut],
) -> Vec<(PathBuf, String)> {
    let mut seen: HashMap<u32, String> = HashMap::new();
    for action in HotkeyAction::ALL {
        let spec = action.get(global);
        if let Ok(hk) = parse_hotkey(spec) {
            seen.insert(hk.id(), format!("{action:?}"));
        }
    }

    let mut conflicts = Vec::new();
    for ws in wallpapers {
        let spec = ws.shortcut.trim();
        if spec.is_empty() {
            continue;
        }
        match parse_hotkey(spec) {
            Ok(hk) => {
                if let Some(prev) = seen.get(&hk.id()) {
                    conflicts.push((
                        ws.path.clone(),
                        format!("'{spec}' conflicts with {prev}"),
                    ));
                } else {
                    let label = ws
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("wallpaper")
                        .to_string();
                    seen.insert(hk.id(), label);
                }
            }
            Err(e) => {
                conflicts.push((ws.path.clone(), format!("Invalid shortcut '{spec}': {e}")));
            }
        }
    }
    conflicts
}

/// Convert an `egui::Key` + modifiers into our canonical shortcut string format.
pub fn format_egui_hotkey(mods: egui::Modifiers, key: egui::Key) -> Option<String> {
    let key_str = match key {
        egui::Key::A => "A",
        egui::Key::B => "B",
        egui::Key::C => "C",
        egui::Key::D => "D",
        egui::Key::E => "E",
        egui::Key::F => "F",
        egui::Key::G => "G",
        egui::Key::H => "H",
        egui::Key::I => "I",
        egui::Key::J => "J",
        egui::Key::K => "K",
        egui::Key::L => "L",
        egui::Key::M => "M",
        egui::Key::N => "N",
        egui::Key::O => "O",
        egui::Key::P => "P",
        egui::Key::Q => "Q",
        egui::Key::R => "R",
        egui::Key::S => "S",
        egui::Key::T => "T",
        egui::Key::U => "U",
        egui::Key::V => "V",
        egui::Key::W => "W",
        egui::Key::X => "X",
        egui::Key::Y => "Y",
        egui::Key::Z => "Z",
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::ArrowRight => "Right",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowUp => "Up",
        egui::Key::ArrowDown => "Down",
        egui::Key::Space => "Space",
        egui::Key::Enter => "Enter",
        egui::Key::Tab => "Tab",
        egui::Key::Backspace => "Backspace",
        egui::Key::Delete => "Delete",
        egui::Key::Insert => "Insert",
        egui::Key::Home => "Home",
        egui::Key::End => "End",
        egui::Key::PageUp => "PageUp",
        egui::Key::PageDown => "PageDown",
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        egui::Key::F11 => "F11",
        egui::Key::F12 => "F12",
        egui::Key::Minus => "Minus",
        egui::Key::Equals => "Equal",
        egui::Key::OpenBracket => "BracketLeft",
        egui::Key::CloseBracket => "BracketRight",
        egui::Key::Semicolon => "Semicolon",
        egui::Key::Comma => "Comma",
        egui::Key::Period => "Period",
        egui::Key::Slash => "Slash",
        egui::Key::Backslash => "Backslash",
        egui::Key::Backtick => "Backquote",
        _ => return None,
    };

    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl");
    }
    if mods.alt {
        parts.push("Alt");
    }
    if mods.shift {
        parts.push("Shift");
    }
    if mods.mac_cmd || mods.command && !mods.ctrl {
        parts.push("Super");
    }
    parts.push(key_str);
    Some(parts.join("+"))
}
