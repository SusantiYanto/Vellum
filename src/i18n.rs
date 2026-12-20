use crate::config::{
    IntervalUnit, Language, MultiMonitorMode, PlaybackOrder, ScaleMode, TransitionDirection,
    TransitionType,
};
use crate::hotkey_spec::HotkeyAction;
use crate::platform::AutoPauseReason;

#[derive(Clone, Copy)]
pub struct Strings {
    pub lang: Language,
}

#[allow(dead_code)]
impl Strings {
    pub const fn new(lang: Language) -> Self {
        Self { lang }
    }

    fn pick<'a>(&self, en: &'a str, id: &'a str) -> &'a str {
        match self.lang {
            Language::English => en,
            Language::Indonesian => id,
        }
    }

    // Navigation & Tabs
    pub fn tab_library(&self) -> &str { self.pick("Library", "Pustaka") }
    pub fn tab_general(&self) -> &str { self.pick("General", "Umum") }
    pub fn tab_display(&self) -> &str { self.pick("Display", "Tampilan") }
    pub fn tab_video(&self) -> &str { self.pick("Video & Performance", "Video & Performa") }
    pub fn tab_shortcuts(&self) -> &str { self.pick("Shortcuts", "Shortcut") }
    pub fn tab_about(&self) -> &str { self.pick("About", "Tentang") }

    // Library actions
    pub fn add_files(&self) -> &str { self.pick("+ Add Files", "+ Tambah File") }
    pub fn add_folder(&self) -> &str { self.pick("+ Add Folder", "+ Tambah Folder") }
    pub fn search_placeholder(&self) -> &str { self.pick("Search wallpapers...", "Cari wallpaper...") }
    pub fn filter_all(&self) -> &str { self.pick("All", "Semua") }
    pub fn filter_favorites(&self) -> &str { self.pick("Favorites", "Favorit") }
    pub fn filter_images(&self) -> &str { self.pick("Images", "Gambar") }
    pub fn filter_videos(&self) -> &str { self.pick("Videos", "Video") }
    pub fn target_monitor(&self) -> &str { self.pick("Target Monitor:", "Monitor Target:") }
    pub fn all_monitors(&self) -> &str { self.pick("All Monitors", "Semua Monitor") }
    pub fn double_click_hint(&self) -> &str {
        self.pick(
            "Click any wallpaper to apply. Drag & drop files or folders anywhere here.",
            "Klik wallpaper untuk langsung memasang. Seret & lepas file atau folder ke sini.",
        )
    }
    pub fn loading_badge(&self) -> &str { self.pick("LOADING", "MEMUAT") }
    pub fn applying_wallpaper(&self) -> &str { self.pick("Applying wallpaper...", "Memasang wallpaper...") }
    pub fn switching_wallpaper(&self) -> &str { self.pick("Switching wallpaper...", "Mengganti wallpaper...") }
    pub fn importing_media(&self) -> &str { self.pick("Importing media...", "Mengimpor media...") }
    pub fn importing_progress(&self, done: usize, total: usize) -> String {
        match self.lang {
            Language::English => format!("Importing {done}/{total}..."),
            Language::Indonesian => format!("Mengimpor {done}/{total}..."),
        }
    }
    pub fn rescanning_folders(&self) -> &str { self.pick("Rescanning folders...", "Memindai folder...") }
    pub fn previewing_transition(&self) -> &str { self.pick("Previewing...", "Pratinjau...") }
    pub fn empty_library_title(&self) -> &str {
        self.pick("No wallpapers yet", "Belum ada wallpaper")
    }
    pub fn empty_library_body(&self) -> &str {
        self.pick(
            "Click \"+ Add Files\", \"+ Add Folder\", or drag & drop images/videos here.",
            "Klik \"+ Tambah File\", \"+ Tambah Folder\", atau seret & lepas gambar/video ke sini.",
        )
    }
    pub fn apply(&self) -> &str { self.pick("Apply", "Pasang") }
    pub fn active_badge(&self) -> &str { self.pick("ACTIVE", "AKTIF") }
    pub fn remove(&self) -> &str { self.pick("Remove", "Hapus") }
    pub fn favorite(&self) -> &str { self.pick("Favorite", "Favorit") }

    // Playlists & Managed folder & Wallpaper Shortcuts
    pub fn playlists_label(&self) -> &str { self.pick("Playlists:", "Playlist:") }
    pub fn all_wallpapers(&self) -> &str { self.pick("All Wallpapers", "Semua Wallpaper") }
    pub fn active_playlist(&self) -> &str { self.pick("Active Playlist:", "Playlist Aktif:") }
    pub fn active_playlist_badge(&self) -> &str { self.pick("PLAYING", "AKTIF") }
    pub fn set_active_playlist(&self) -> &str { self.pick("Set as Active", "Jadikan Aktif") }
    pub fn new_playlist(&self) -> &str { self.pick("+ New Playlist", "+ Playlist Baru") }
    pub fn playlist_name_placeholder(&self) -> &str { self.pick("Playlist name...", "Nama playlist...") }
    pub fn create(&self) -> &str { self.pick("Create", "Buat") }
    pub fn cancel(&self) -> &str { self.pick("Cancel", "Batal") }
    pub fn delete_playlist(&self) -> &str { self.pick("Delete Playlist", "Hapus Playlist") }
    pub fn rename(&self) -> &str { self.pick("Rename", "Ubah Nama") }
    pub fn add_to_playlist(&self) -> &str { self.pick("Playlists", "Playlist") }
    pub fn no_playlists_yet(&self) -> &str { self.pick("No playlists created yet.", "Belum ada playlist.") }
    pub fn empty_playlist_hint(&self) -> &str {
        self.pick(
            "This playlist is empty. Add files here or right-click any wallpaper in All Wallpapers to add it.",
            "Playlist ini kosong. Tambahkan file di sini atau klik kanan wallpaper di Semua Wallpaper untuk memasukkannya.",
        )
    }
    pub fn set_shortcut(&self) -> &str { self.pick("Set Shortcut", "Atur Shortcut") }
    pub fn clear_shortcut(&self) -> &str { self.pick("Clear", "Hapus") }
    pub fn wallpaper_shortcuts_header(&self) -> &str {
        self.pick("Custom Wallpaper Shortcuts", "Shortcut Khusus Wallpaper")
    }
    pub fn wallpaper_shortcuts_desc(&self) -> &str {
        self.pick(
            "Press a wallpaper's custom shortcut from anywhere to immediately activate it. You can also set shortcuts from each card in Library.",
            "Tekan shortcut khusus sebuah wallpaper dari mana saja untuk langsung mengaktifkannya. Anda juga bisa mengaturnya dari setiap kartu di Pustaka.",
        )
    }
    pub fn no_wallpaper_shortcuts(&self) -> &str {
        self.pick(
            "No custom wallpaper shortcuts assigned yet. Right-click a wallpaper in Library -> Set Shortcut.",
            "Belum ada shortcut khusus wallpaper. Klik kanan wallpaper di Pustaka -> Atur Shortcut.",
        )
    }
    pub fn recording_wallpaper_shortcut(&self) -> &str {
        self.pick(
            "Press key combination for this wallpaper (Esc to cancel):",
            "Tekan kombinasi tombol untuk wallpaper ini (Esc untuk batal):",
        )
    }
    pub fn managed_folder_label(&self) -> &str {
        self.pick("Vellum Wallpapers Folder", "Folder Wallpaper Vellum")
    }
    pub fn managed_folder_desc(&self) -> &str {
        self.pick(
            "Files you add or drag into Vellum are automatically copied here so they stay safe even if moved or deleted elsewhere.",
            "File yang Anda tambah atau seret ke Vellum otomatis disalin ke folder ini agar tetap aman walau file aslinya dipindah atau dihapus.",
        )
    }
    pub fn tray_playlists(&self) -> &str { self.pick("Active Playlist", "Playlist Aktif") }

    // Multi-select batch actions
    pub fn select_mode(&self) -> &str { self.pick("Select", "Pilih") }
    pub fn done_selecting(&self) -> &str { self.pick("Done", "Selesai") }
    pub fn selected_count(&self, n: usize) -> String {
        match self.lang {
            Language::English => format!("{n} selected"),
            Language::Indonesian => format!("{n} dipilih"),
        }
    }
    pub fn select_all(&self) -> &str { self.pick("Select All", "Pilih Semua") }
    pub fn clear_selection(&self) -> &str { self.pick("Clear", "Batal") }
    pub fn create_playlist_from_selection(&self) -> &str {
        self.pick("New Playlist", "Buat Playlist")
    }
    pub fn add_selection_to_playlist(&self) -> &str {
        self.pick("Add to Playlist", "Tambah ke Playlist")
    }
    pub fn remove_from_playlist(&self) -> &str {
        self.pick("Remove from Playlist", "Keluarkan dari Playlist")
    }
    pub fn delete_selected(&self) -> &str { self.pick("Delete", "Hapus") }

    // Playback bar
    pub fn prev(&self) -> &str { self.pick("Previous", "Sebelumnya") }
    pub fn next(&self) -> &str { self.pick("Next", "Berikutnya") }
    pub fn random(&self) -> &str { self.pick("Random", "Acak") }
    pub fn pause(&self) -> &str { self.pick("Pause", "Jeda") }
    pub fn resume(&self) -> &str { self.pick("Resume", "Lanjut") }
    pub fn mute(&self) -> &str { self.pick("Mute", "Bisukan") }
    pub fn unmute(&self) -> &str { self.pick("Unmute", "Bunyikan") }
    pub fn paused_auto(&self, reason: AutoPauseReason) -> &str {
        match reason {
            AutoPauseReason::FullscreenApp => self.pick("Auto-paused (Fullscreen app)", "Jeda otomatis (Aplikasi fullscreen)"),
            AutoPauseReason::ScreenLocked => self.pick("Auto-paused (Screen locked)", "Jeda otomatis (Layar terkunci)"),
            AutoPauseReason::OnBattery => self.pick("Auto-paused (Battery mode)", "Jeda otomatis (Mode baterai)"),
        }
    }
    pub fn daemon_connected(&self) -> &str { self.pick("Daemon active", "Daemon aktif") }
    pub fn daemon_disconnected(&self) -> &str { self.pick("Daemon offline", "Daemon tidak aktif") }
    pub fn start_daemon(&self) -> &str { self.pick("Start Engine", "Jalankan Engine") }
    pub fn daemon_offline_banner(&self) -> &str {
        self.pick(
            "Background wallpaper engine is offline — start it to render wallpapers on your desktop.",
            "Engine wallpaper latar belakang belum aktif — jalankan untuk menampilkan wallpaper di desktop.",
        )
    }

    // General tab
    pub fn start_with_windows(&self) -> &str {
        #[cfg(target_os = "windows")]
        {
            self.pick("Start Vellum with Windows", "Mulai Vellum bersama Windows")
        }
        #[cfg(target_os = "macos")]
        {
            self.pick("Start Vellum at login (macOS)", "Mulai Vellum saat login (macOS)")
        }
        #[cfg(target_os = "linux")]
        {
            self.pick("Start Vellum on login (Linux)", "Mulai Vellum saat login (Linux)")
        }
    }
    pub fn language_label(&self) -> &str { self.pick("Language", "Bahasa") }
    pub fn watched_folders(&self) -> &str { self.pick("Watched Wallpaper Folders", "Folder Sumber Wallpaper") }
    pub fn watched_folders_desc(&self) -> &str {
        self.pick(
            "New images and videos placed in these folders are automatically added to your library.",
            "Gambar dan video baru di folder ini akan otomatis masuk ke daftar wallpaper.",
        )
    }
    pub fn no_watched_folders(&self) -> &str { self.pick("No watched folders added.", "Belum ada folder dipantau.") }
    pub fn rescan_folders(&self) -> &str { self.pick("Rescan Now", "Pindai Ulang") }
    pub fn portable_mode_active(&self) -> &str { self.pick("Portable mode: Active", "Mode portabel: Aktif") }
    pub fn portable_mode_standard(&self) -> &str { self.pick("Portable mode: Standard installation", "Mode portabel: Instalasi standar") }

    // Display tab
    pub fn scale_mode(&self) -> &str { self.pick("Scale Mode", "Mode Skala") }
    pub fn multi_monitor_mode(&self) -> &str { self.pick("Multi-Monitor Mode", "Mode Multi-Monitor") }
    pub fn transition_type(&self) -> &str { self.pick("Transition Animation", "Animasi Transisi") }
    pub fn transition_direction(&self) -> &str { self.pick("Transition Direction", "Arah Transisi") }
    pub fn transition_duration(&self) -> &str { self.pick("Transition Duration", "Durasi Transisi") }
    pub fn auto_change(&self) -> &str { self.pick("Auto-change wallpaper", "Ganti wallpaper otomatis") }
    pub fn interval(&self) -> &str { self.pick("Interval", "Interval") }
    pub fn playback_order(&self) -> &str { self.pick("Playback Order", "Urutan Pemutaran") }
    pub fn favorites_only(&self) -> &str { self.pick("Play favorites only", "Putar favorit saja") }

    pub fn scale_mode_name(&self, m: ScaleMode) -> &str {
        match m {
            ScaleMode::Fill => self.pick("Fill (Crop to cover)", "Fill (Penuhi layar)"),
            ScaleMode::Fit => self.pick("Fit (Letterbox)", "Fit (Sesuaikan)"),
            ScaleMode::Stretch => self.pick("Stretch", "Stretch (Rentangkan)"),
            ScaleMode::Center => self.pick("Center (Original size)", "Center (Tengah)"),
        }
    }

    pub fn monitor_mode_name(&self, m: MultiMonitorMode) -> &str {
        match m {
            MultiMonitorMode::Same => self.pick("Same wallpaper on all monitors", "Sama di semua monitor"),
            MultiMonitorMode::PerMonitor => self.pick("Independent per monitor", "Berbeda tiap monitor"),
            MultiMonitorMode::Span => self.pick("Span across all monitors", "Membentang lintas monitor"),
        }
    }

    pub fn transition_name(&self, t: TransitionType) -> &str {
        match t {
            TransitionType::None => self.pick("None (Instant)", "Tanpa animasi"),
            TransitionType::Random => self.pick("Random (All 30)", "Acak (Semua 30)"),
            TransitionType::Fade => self.pick("Fade", "Fade (Memudar)"),
            TransitionType::Slide => self.pick("Slide", "Slide (Geser)"),
            TransitionType::Zoom => self.pick("Zoom", "Zoom (Membesar)"),
            TransitionType::Wipe => self.pick("Wipe", "Wipe (Sapu)"),
            TransitionType::AngledWipe => self.pick("Diagonal Wipe", "Sapu Diagonal"),
            TransitionType::CircleReveal => self.pick("Circle Grow", "Lingkaran Tumbuh"),
            TransitionType::OuterShrink => self.pick("Iris Shrink", "Iris Mengecil"),
            TransitionType::ClockWipe => self.pick("Clock Sweep", "Sapu Jam"),
            TransitionType::DiamondReveal => self.pick("Diamond", "Berlian"),
            TransitionType::SplitCurtain => self.pick("Split Curtain", "Tirai Belah"),
            TransitionType::Blinds => self.pick("Venetian Blinds", "Kisi-kisi"),
            TransitionType::GridFlip => self.pick("Grid Flip", "Balik Ubin"),
            TransitionType::Hexagonalize => self.pick("Hexagon", "Heksagon"),
            TransitionType::WaveWipe => self.pick("Wave Sweep", "Sapu Gelombang"),
            TransitionType::Ripple => self.pick("Water Ripple", "Riak Air"),
            TransitionType::Swirl => self.pick("Vortex Swirl", "Pusaran"),
            TransitionType::Morph => self.pick("Fluid Morph", "Morfing Cair"),
            TransitionType::Burn => self.pick("Ember Burn", "Bara Api"),
            TransitionType::InkBleed => self.pick("Ink Bleed", "Tinta Meresap"),
            TransitionType::LensBlur => self.pick("Optical Blur", "Blur Optik"),
            TransitionType::ZoomBlur => self.pick("Whip Zoom", "Zoom Kilat"),
            TransitionType::CubeRotate => self.pick("3D Cube", "Kubus 3D"),
            TransitionType::PageCurl => self.pick("Page Curl", "Lipat Kertas"),
            TransitionType::Doorway => self.pick("3D Doorway", "Pintu 3D"),
            TransitionType::Pinwheel => self.pick("Pinwheel", "Kincir"),
            TransitionType::Dissolve => self.pick("Dissolve", "Butiran"),
            TransitionType::Glitch => self.pick("RGB Glitch", "Glitch RGB"),
            TransitionType::Pixelate => self.pick("Pixelate", "Piksel Retro"),
            TransitionType::DoomMelt => self.pick("Liquid Melt", "Leleh Vertikal"),
            TransitionType::Kaleidoscope => self.pick("Kaleidoscope", "Kaleidoskop"),
        }
    }

    pub fn transition_cat_classic(&self) -> &str { self.pick("Classic", "Klasik") }
    pub fn transition_cat_geometric(&self) -> &str { self.pick("Geometric", "Geometris") }
    pub fn transition_cat_fluid(&self) -> &str { self.pick("Fluid & Optical", "Cair & Optik") }
    pub fn transition_cat_3d(&self) -> &str { self.pick("3D & Physical", "3D & Fisik") }
    pub fn transition_cat_stylized(&self) -> &str { self.pick("Stylized & Retro", "Gaya & Retro") }
    pub fn preview_transition(&self) -> &str { self.pick("Preview on Desktop", "Pratinjau di Desktop") }

    pub fn direction_name(&self, d: TransitionDirection) -> &str {
        match d {
            TransitionDirection::Left => self.pick("From Left", "Dari Kiri"),
            TransitionDirection::Right => self.pick("From Right", "Dari Kanan"),
            TransitionDirection::Up => self.pick("From Top", "Dari Atas"),
            TransitionDirection::Down => self.pick("From Bottom", "Dari Bawah"),
            TransitionDirection::Random => self.pick("Random", "Acak"),
        }
    }

    pub fn order_name(&self, o: PlaybackOrder) -> &str {
        match o {
            PlaybackOrder::Sequential => self.pick("Sequential", "Berurutan"),
            PlaybackOrder::Random => self.pick("Random (Shuffle)", "Acak"),
        }
    }

    pub fn unit_name(&self, u: IntervalUnit) -> &str {
        match u {
            IntervalUnit::Minutes => self.pick("Minutes", "Menit"),
            IntervalUnit::Hours => self.pick("Hours", "Jam"),
        }
    }

    // Video & Performance tab
    pub fn mute_video(&self) -> &str { self.pick("Mute video audio (recommended)", "Bisukan suara video (disarankan)") }
    pub fn volume(&self) -> &str { self.pick("Volume", "Volume") }
    pub fn fps_limit(&self) -> &str { self.pick("Video FPS Limit", "Batas FPS Video") }
    pub fn hardware_decode(&self) -> &str {
        #[cfg(target_os = "windows")]
        {
            self.pick(
                "Hardware video decoding (D3D11VA / GPU)",
                "Hardware video decoding (D3D11VA / GPU)",
            )
        }
        #[cfg(target_os = "macos")]
        {
            self.pick(
                "Hardware video decoding (VideoToolbox / GPU)",
                "Hardware video decoding (VideoToolbox / GPU)",
            )
        }
        #[cfg(target_os = "linux")]
        {
            self.pick(
                "Hardware video decoding (VA-API / GPU)",
                "Hardware video decoding (VA-API / GPU)",
            )
        }
    }
    pub fn auto_pause_header(&self) -> &str { self.pick("Auto-Pause (Power Saving)", "Jeda Otomatis (Hemat Daya)") }
    pub fn pause_fullscreen(&self) -> &str { self.pick("Pause when a fullscreen app or game is active", "Jeda saat aplikasi fullscreen atau game aktif") }
    pub fn pause_lock(&self) -> &str { self.pick("Pause when the screen is locked", "Jeda saat layar terkunci") }
    pub fn pause_battery(&self) -> &str { self.pick("Pause on battery power or battery saver", "Jeda saat menggunakan baterai atau mode hemat daya") }
    pub fn ffmpeg_available(&self) -> &str { self.pick("FFmpeg detected — all video formats ready.", "FFmpeg terdeteksi — semua format video siap.") }
    pub fn ffmpeg_missing(&self) -> &str {
        self.pick(
            "FFmpeg not found in app folder or PATH. Images/GIF/WebP work natively; install FFmpeg for MP4/MKV/WebM/MOV/AVI.",
            "FFmpeg tidak ditemukan di folder aplikasi atau PATH. Gambar/GIF/WebP tetap berjalan; pasang FFmpeg untuk MP4/MKV/WebM/MOV/AVI.",
        )
    }

    // Shortcuts tab
    pub fn shortcuts_desc(&self) -> &str {
        self.pick(
            "Click \"Record\" and press a key combination (e.g. Ctrl+Alt+Right). Press Escape to cancel.",
            "Klik \"Rekam\" lalu tekan kombinasi tombol (misal Ctrl+Alt+Right). Tekan Escape untuk batal.",
        )
    }
    pub fn record(&self) -> &str { self.pick("Record", "Rekam") }
    pub fn press_keys(&self) -> &str { self.pick("Press keys...", "Tekan tombol...") }
    pub fn reset_defaults(&self) -> &str { self.pick("Reset to Defaults", "Reset ke Default") }
    pub fn hotkey_conflict_header(&self) -> &str { self.pick("Shortcut Conflict Warning", "Peringatan Bentrok Shortcut") }

    pub fn hotkey_action_name(&self, a: HotkeyAction) -> &str {
        match a {
            HotkeyAction::NextWallpaper => self.pick("Next wallpaper", "Wallpaper berikutnya"),
            HotkeyAction::PrevWallpaper => self.pick("Previous wallpaper", "Wallpaper sebelumnya"),
            HotkeyAction::RandomWallpaper => self.pick("Random wallpaper", "Wallpaper acak"),
            HotkeyAction::TogglePause => self.pick("Pause / Resume video", "Pause / Lanjut video"),
            HotkeyAction::ToggleMute => self.pick("Mute / Unmute video", "Mute / Unmute video"),
            HotkeyAction::OpenSettings => self.pick("Open Vellum window", "Buka jendela Vellum"),
        }
    }

    // About tab
    pub fn about_tagline(&self) -> &str {
        self.pick(
            "Lightweight, GPU-accelerated desktop wallpaper engine written in Rust.",
            "Aplikasi wallpaper desktop ringan berbasis GPU yang ditulis dengan Rust.",
        )
    }
    pub fn version_label(&self) -> &str { self.pick("Version", "Versi") }
    pub fn config_location(&self) -> &str { self.pick("Configuration File", "Lokasi File Konfigurasi") }
    pub fn open_config_folder(&self) -> &str { self.pick("Open Folder", "Buka Folder") }
    pub fn privacy_note(&self) -> &str {
        self.pick(
            "100% local & private — no internet access, no accounts, no telemetry.",
            "100% lokal & privat — tanpa koneksi internet, tanpa akun, tanpa telemetri.",
        )
    }
    pub fn no_active_wallpaper(&self) -> &str {
        self.pick("No active wallpaper", "Belum ada wallpaper aktif")
    }
    pub fn drop_overlay_hint(&self) -> &str {
        self.pick(
            "Drop images, videos, or folders to import into Vellum",
            "Lepas gambar, video, atau folder untuk diimpor ke Vellum",
        )
    }
    pub fn displays_label(&self) -> &str {
        self.pick("Displays", "Layar")
    }
    pub fn displays_detected(&self, n: usize) -> String {
        match self.lang {
            Language::English => format!("{n} detected"),
            Language::Indonesian => format!("{n} terdeteksi"),
        }
    }

    // Tray menu
    pub fn tray_open(&self) -> &str { self.pick("Open Vellum", "Buka Vellum") }
    pub fn tray_next(&self) -> &str { self.pick("Next Wallpaper", "Wallpaper Berikutnya") }
    pub fn tray_prev(&self) -> &str { self.pick("Previous Wallpaper", "Wallpaper Sebelumnya") }
    pub fn tray_random(&self) -> &str { self.pick("Random Wallpaper", "Wallpaper Acak") }
    pub fn tray_pause(&self) -> &str { self.pick("Pause Video", "Jeda Video") }
    pub fn tray_resume(&self) -> &str { self.pick("Resume Video", "Lanjutkan Video") }
    pub fn tray_mute(&self) -> &str { self.pick("Mute Audio", "Bisukan Suara") }
    pub fn tray_unmute(&self) -> &str { self.pick("Unmute Audio", "Bunyikan Suara") }
    pub fn tray_favorites_only(&self) -> &str { self.pick("Favorites Only", "Favorit Saja") }
    pub fn tray_quit(&self) -> &str { self.pick("Quit Vellum", "Keluar Vellum") }
}
