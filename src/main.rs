mod data;
mod domain;
mod gui;

use eframe::egui;

use crate::gui::LcmsViewerApp;

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_maximized(true)
            .with_inner_size([1440.0, 920.0]),
        ..Default::default()
    };

    eframe::run_native(
        "LC-MS Viewer",
        native_options,
        Box::new(|_creation_context| Ok(Box::new(LcmsViewerApp::load_sample()))),
    )
}
