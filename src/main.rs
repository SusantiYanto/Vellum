#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod daemon;
mod hotkey_spec;
mod i18n;
mod ipc;
mod media;
mod playback;
mod platform;
mod renderer;
mod ui;

use ipc::{IpcCommand, IpcResponse};
use std::path::PathBuf;

fn main() {
    init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first().map(|s| s.as_str()) {
        match first {
            "--settings" => {
                if let Err(e) = ui::run_settings_ui() {
                    log::error!("Settings UI exited with error: {e}");
                }
                return;
            }
            "--next" => {
                handle_cli(IpcCommand::NextWallpaper { monitor_id: None });
                return;
            }
            "--prev" => {
                handle_cli(IpcCommand::PrevWallpaper { monitor_id: None });
                return;
            }
            "--random" => {
                handle_cli(IpcCommand::RandomWallpaper { monitor_id: None });
                return;
            }
            "--pause" => {
                handle_cli(IpcCommand::TogglePause);
                return;
            }
            "--mute" => {
                handle_cli(IpcCommand::ToggleMute);
                return;
            }
            "--set" => {
                if let Some(p) = args.get(1) {
                    handle_cli(IpcCommand::SetWallpaper {
                        path: PathBuf::from(p),
                        monitor_id: None,
                    });
                }
                return;
            }
            "--status" => {
                match ipc::send_command(IpcCommand::GetStatus) {
                    Ok(IpcResponse::Status(st)) => {
                        if let Ok(json) = serde_json::to_string_pretty(&st) {
                            println!("{json}");
                        }
                    }
                    Ok(other) => println!("{other:?}"),
                    Err(e) => eprintln!("Error: {e}"),
                }
                return;
            }
            "--quit" => {
                handle_cli(IpcCommand::Quit);
                return;
            }
            _ => {}
        }
    }

    // Daemon mode: enforce single instance. If already running, ask the existing daemon
    // to open the Settings window and exit cleanly.
    let _guard = match platform::SingleInstanceGuard::try_acquire() {
        Some(g) => g,
        None => {
            log::info!("Vellum daemon is already running; opening Settings window");
            let _ = ipc::send_command(IpcCommand::OpenSettings);
            return;
        }
    };

    log::info!(
        "Starting Vellum v{} daemon (config: {})",
        env!("CARGO_PKG_VERSION"),
        config::Config::config_path().display()
    );

    if let Err(e) = daemon::run_daemon() {
        log::error!("Daemon terminated with error: {e}");
    }
}

fn handle_cli(cmd: IpcCommand) {
    match ipc::send_command(cmd) {
        Ok(resp) => println!("{resp:?}"),
        Err(e) => eprintln!("Error: {e}"),
    }
}

fn init_logging() {
    let _ = env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("vellum=info,wgpu=warn"),
    )
    .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Language, TransitionType};
    use crate::daemon::tray::generate_vellum_icon_rgba;
    use crate::hotkey_spec::{self, HotkeyAction};
    use crate::i18n::Strings;
    use crate::media;
    use crate::playback::ffmpeg::compute_target_video_size;
    use std::path::Path;

    #[test]
    fn config_defaults_and_roundtrip() {
        let mut cfg = Config::default();
        assert_eq!(cfg.general.language, Language::English);
        assert!(cfg.video.muted);
        assert_eq!(cfg.video.fps_limit, 30);
        assert_eq!(cfg.display.transition, TransitionType::Fade);
        assert_eq!(cfg.display.transition_duration_ms, 800);

        // Sanitize clamps out-of-range values
        cfg.display.transition_duration_ms = 99999;
        cfg.video.fps_limit = 144;
        cfg.video.volume = 2.5;
        cfg.sanitize();
        assert_eq!(cfg.display.transition_duration_ms, 2000);
        assert_eq!(cfg.video.fps_limit, 30);
        assert_eq!(cfg.video.volume, 1.0);

        // Favorites toggle
        let p = Path::new("C:\\wallpapers\\sky.jpg");
        assert!(!cfg.is_favorite(p));
        assert!(cfg.toggle_favorite(p));
        assert!(cfg.is_favorite(p));
        assert!(!cfg.toggle_favorite(p));

        // TOML serialization roundtrip
        let toml_str = toml::to_string_pretty(&cfg).expect("serialize toml");
        let parsed: Config = toml::from_str(&toml_str).expect("deserialize toml");
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn default_hotkeys_parse_and_detect_conflicts() {
        let mut sc = config::ShortcutsConfig::default();
        assert!(hotkey_spec::find_internal_conflicts(&sc).is_empty());
        for action in HotkeyAction::ALL {
            assert!(
                hotkey_spec::parse_hotkey(action.get(&sc)).is_ok(),
                "default hotkey {:?} should parse",
                action
            );
        }

        // Introduce conflict
        sc.prev_wallpaper = sc.next_wallpaper.clone();
        let conflicts = hotkey_spec::find_internal_conflicts(&sc);
        assert_eq!(conflicts.len(), 1);
    }

    #[test]
    fn f3_media_extensions_supported() {
        for ext in [
            "jpg", "jpeg", "png", "bmp", "webp", "gif", "tiff", "tif", "mp4", "mkv", "webm",
            "mov", "avi",
        ] {
            let name = format!("sample.{ext}");
            assert!(
                media::is_supported_media(Path::new(&name)),
                "format .{ext} must be supported"
            );
        }
        assert!(!media::is_supported_media(Path::new("readme.txt")));
    }

    #[test]
    fn nv12_video_downscale_preserves_even_dimensions() {
        assert_eq!(compute_target_video_size(3840, 2160, 1920, 1080), (1920, 1080));
        assert_eq!(compute_target_video_size(1280, 720, 1920, 1080), (1280, 720));
        let (w, h) = compute_target_video_size(1921, 1081, 1280, 720);
        assert_eq!(w % 2, 0);
        assert_eq!(h % 2, 0);
    }

    #[test]
    fn i18n_english_and_indonesian() {
        let en = Strings::new(Language::English);
        let id = Strings::new(Language::Indonesian);
        assert_eq!(en.tab_general(), "General");
        assert_eq!(id.tab_general(), "Umum");
        assert_ne!(en.tray_next(), id.tray_next());
    }

    #[test]
    fn tray_icon_generation_valid() {
        let rgba = generate_vellum_icon_rgba(32);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(rgba.iter().any(|&b| b > 0));
    }

    #[test]
    fn playlists_and_wallpaper_shortcuts() {
        let mut cfg = Config::default();
        let pid = cfg.create_playlist("Anime").expect("create playlist");
        let p1 = PathBuf::from("C:\\fake\\a.mp4");
        let p2 = PathBuf::from("C:\\fake\\b.png");
        cfg.add_to_playlist(&pid, &p1);
        assert!(cfg.is_in_playlist(&pid, &p1));
        assert!(!cfg.is_in_playlist(&pid, &p2));

        // Per-wallpaper shortcut + conflict detection
        cfg.set_wallpaper_shortcut(&p1, Some("Ctrl+Alt+1".to_string()));
        assert_eq!(cfg.get_wallpaper_shortcut(&p1), Some("Ctrl+Alt+1"));
        assert!(hotkey_spec::find_wallpaper_shortcut_conflicts(
            &cfg.shortcuts,
            &cfg.library.wallpaper_shortcuts
        )
        .is_empty());

        // Conflict with another wallpaper
        cfg.set_wallpaper_shortcut(&p2, Some("Ctrl+Alt+1".to_string()));
        assert_eq!(
            hotkey_spec::find_wallpaper_shortcut_conflicts(
                &cfg.shortcuts,
                &cfg.library.wallpaper_shortcuts
            )
            .len(),
            1
        );

        // Conflict with global shortcut
        cfg.set_wallpaper_shortcut(&p2, Some(cfg.shortcuts.next_wallpaper.clone()));
        assert_eq!(
            hotkey_spec::find_wallpaper_shortcut_conflicts(
                &cfg.shortcuts,
                &cfg.library.wallpaper_shortcuts
            )
            .len(),
            1
        );

        // Removing wallpaper cleans up playlists and shortcuts
        cfg.remove_wallpaper(&p1);
        assert!(!cfg.is_in_playlist(&pid, &p1));
        assert_eq!(cfg.get_wallpaper_shortcut(&p1), None);

        cfg.library.active_playlist_id = Some(pid.clone());
        cfg.delete_playlist(&pid);
        assert_eq!(cfg.library.active_playlist_id, None);
    }

    #[test]
    fn all_transitions_roundtrip_and_localized() {
        assert_eq!(TransitionType::ALL.len(), 32);
        assert_eq!(TransitionType::CONCRETE.len(), 30);
        let en = Strings::new(Language::English);
        let id = Strings::new(Language::Indonesian);
        for tr in TransitionType::ALL {
            assert!(!en.transition_name(tr).is_empty());
            assert!(!id.transition_name(tr).is_empty());
            let mut cfg = Config::default();
            cfg.display.transition = tr;
            let s = toml::to_string(&cfg).expect("serialize transition");
            let parsed: Config = toml::from_str(&s).expect("deserialize transition");
            assert_eq!(parsed.display.transition, tr);
        }
    }
}

