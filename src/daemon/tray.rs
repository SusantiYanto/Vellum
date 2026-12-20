use crate::config::{Language, Playlist};
#[cfg(not(target_os = "windows"))]
use crate::i18n::Strings;
use std::collections::HashMap;
#[cfg(not(target_os = "windows"))]
use tray_icon::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::menu::MenuId;
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub struct TrayController {
    #[allow(dead_code)] // Held alive to keep the system tray icon visible on Windows.
    tray: TrayIcon,
    pub id_open: MenuId,
    pub id_next: MenuId,
    pub id_prev: MenuId,
    pub id_random: MenuId,
    pub id_pause: MenuId,
    pub id_mute: MenuId,
    pub id_fav_only: MenuId,
    pub id_quit: MenuId,
    /// Maps tray menu item ID -> `None` (All Wallpapers) or `Some(playlist_id)`.
    pub playlist_ids: HashMap<MenuId, Option<String>>,
}

impl TrayController {
    pub fn new(
        lang: Language,
        paused: bool,
        muted: bool,
        favorites_only: bool,
        playlists: &[Playlist],
        active_playlist_id: Option<&str>,
    ) -> Result<Self, String> {
        let icon = build_vellum_tray_icon()?;

        #[cfg(not(target_os = "windows"))]
        let (menu, ids, playlist_ids) = build_menu(
            lang,
            paused,
            muted,
            favorites_only,
            playlists,
            active_playlist_id,
        );
        #[cfg(target_os = "windows")]
        let (ids, playlist_ids) = {
            let _ = (lang, paused, muted, favorites_only, playlists, active_playlist_id);
            (
                (
                    MenuId::new("open"),
                    MenuId::new("next"),
                    MenuId::new("prev"),
                    MenuId::new("random"),
                    MenuId::new("pause"),
                    MenuId::new("mute"),
                    MenuId::new("fav_only"),
                    MenuId::new("quit"),
                ),
                HashMap::new(),
            )
        };

        #[allow(unused_mut)]
        let mut builder = TrayIconBuilder::new()
            .with_tooltip("Vellum — Lightweight Wallpaper Engine")
            .with_icon(icon);

        // On Windows we render our custom monochrome Swiss dark layered popup menu on right-click
        // instead of allocating/using Windows' default bright-white Win32 TrackPopupMenu.
        #[cfg(not(target_os = "windows"))]
        {
            builder = builder.with_menu(Box::new(menu));
        }

        let tray = builder
            .build()
            .map_err(|e| format!("Failed to create system tray icon: {e}"))?;

        Ok(Self {
            tray,
            id_open: ids.0,
            id_next: ids.1,
            id_prev: ids.2,
            id_random: ids.3,
            id_pause: ids.4,
            id_mute: ids.5,
            id_fav_only: ids.6,
            id_quit: ids.7,
            playlist_ids,
        })
    }

    pub fn refresh_menu(
        &mut self,
        lang: Language,
        paused: bool,
        muted: bool,
        favorites_only: bool,
        playlists: &[Playlist],
        active_playlist_id: Option<&str>,
    ) {
        #[cfg(not(target_os = "windows"))]
        {
            let (menu, ids, playlist_ids) = build_menu(
                lang,
                paused,
                muted,
                favorites_only,
                playlists,
                active_playlist_id,
            );
            self.id_open = ids.0;
            self.id_next = ids.1;
            self.id_prev = ids.2;
            self.id_random = ids.3;
            self.id_pause = ids.4;
            self.id_mute = ids.5;
            self.id_fav_only = ids.6;
            self.id_quit = ids.7;
            self.playlist_ids = playlist_ids;
            self.tray.set_menu(Some(Box::new(menu)));
        }
        #[cfg(target_os = "windows")]
        let _ = (lang, paused, muted, favorites_only, playlists, active_playlist_id);
    }
}

#[cfg(not(target_os = "windows"))]
type MenuIds = (
    MenuId,
    MenuId,
    MenuId,
    MenuId,
    MenuId,
    MenuId,
    MenuId,
    MenuId,
);

#[cfg(not(target_os = "windows"))]
fn build_menu(
    lang: Language,
    paused: bool,
    muted: bool,
    favorites_only: bool,
    playlists: &[Playlist],
    active_playlist_id: Option<&str>,
) -> (Menu, MenuIds, HashMap<MenuId, Option<String>>) {
    let s = Strings::new(lang);
    let menu = Menu::new();
    let mut playlist_ids = HashMap::new();

    let open = MenuItem::new(s.tray_open(), true, None);
    let next = MenuItem::new(s.tray_next(), true, None);
    let prev = MenuItem::new(s.tray_prev(), true, None);
    let random = MenuItem::new(s.tray_random(), true, None);
    let pause = MenuItem::new(
        if paused { s.tray_resume() } else { s.tray_pause() },
        true,
        None,
    );
    let mute = MenuItem::new(
        if muted { s.tray_unmute() } else { s.tray_mute() },
        true,
        None,
    );
    let fav_only = CheckMenuItem::new(s.tray_favorites_only(), true, favorites_only, None);
    let quit = MenuItem::new(s.tray_quit(), true, None);

    let ids = (
        open.id().clone(),
        next.id().clone(),
        prev.id().clone(),
        random.id().clone(),
        pause.id().clone(),
        mute.id().clone(),
        fav_only.id().clone(),
        quit.id().clone(),
    );

    let _ = menu.append(&open);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&next);
    let _ = menu.append(&prev);
    let _ = menu.append(&random);

    if !playlists.is_empty() {
        let submenu = Submenu::new(s.tray_playlists(), true);
        let all_item = CheckMenuItem::new(
            s.all_wallpapers(),
            true,
            active_playlist_id.is_none(),
            None,
        );
        playlist_ids.insert(all_item.id().clone(), None);
        let _ = submenu.append(&all_item);
        for pl in playlists {
            let checked = active_playlist_id == Some(pl.id.as_str());
            let label = format!("{} ({})", pl.name, pl.items.len());
            let item = CheckMenuItem::new(label, true, checked, None);
            playlist_ids.insert(item.id().clone(), Some(pl.id.clone()));
            let _ = submenu.append(&item);
        }
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&submenu);
    }

    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause);
    let _ = menu.append(&mute);
    let _ = menu.append(&fav_only);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);

    (menu, ids, playlist_ids)
}

/// Master 256×256 transparent PNG of Vellum's Layered Canvas Sheets brand icon.
pub const VELLUM_ICON_PNG: &[u8] = include_bytes!("../../assets/icons/vellum_icon.png");

/// Decode Vellum's brand icon PNG and resize cleanly to `size x size` RGBA8 bytes.
pub fn generate_vellum_icon_rgba(size: u32) -> Vec<u8> {
    let target = size.max(1);
    if let Ok(img) = image::load_from_memory(VELLUM_ICON_PNG) {
        let resized = if img.width() == target && img.height() == target {
            img.to_rgba8()
        } else {
            img.resize_exact(target, target, image::imageops::FilterType::Lanczos3)
                .to_rgba8()
        };
        return resized.into_raw();
    }
    vec![24u8; (target * target * 4) as usize]
}

fn build_vellum_tray_icon() -> Result<Icon, String> {
    let size = 32;
    let rgba = generate_vellum_icon_rgba(size);
    Icon::from_rgba(rgba, size, size).map_err(|e| format!("Failed to build tray icon: {e}"))
}
