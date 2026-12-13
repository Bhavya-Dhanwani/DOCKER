//! Desktop app for Sasta Docker: containers, images, volumes and networks.
//! It talks to the engine only through the sibling `docker` CLI, on background threads.
#![windows_subsystem = "windows"] // no terminal window next to the app
mod app;
mod catalog;
mod catalog_dialog;
mod charts;
mod console;
mod dialogs;
mod engine;
mod format;
mod group_dialog;
mod groups;
mod login_dialog;
mod parse;
mod spec;
mod state;
mod tabs;
mod theme;
mod usage;
mod worker;

use eframe::egui;

/// the logo as 128x128 RGBA: a card for the window icon, a white silhouette (tinted to the theme) for the sidebar
pub struct Logo;
pub const LOGO: Logo = Logo;
const LOGO_RGBA: &[u8] = include_bytes!("icon.rgba");
const SIDEBAR_RGBA: &[u8] = include_bytes!("sidebar.rgba");
impl Logo {
    pub fn to_color_image(&self) -> egui::ColorImage {
        egui::ColorImage::from_rgba_unmultiplied([256, 256], SIDEBAR_RGBA)
    }
}

fn main() -> eframe::Result {
    // macOS: the Dock shows the bundle's icon; setting one here would replace it with the small bare whale.
    // An empty one says "leave it" (none at all would put egui's own logo there).
    let icon = if cfg!(target_os = "macos") { egui::IconData::default() } else { egui::IconData { rgba: LOGO_RGBA.to_vec(), width: 128, height: 128 } };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1040.0, 680.0]).with_min_inner_size([760.0, 440.0]).with_title("Sasta Docker").with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("docker-gui", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
