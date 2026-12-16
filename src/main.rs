mod config;
mod discovery;
mod launcher;
mod profiles;
mod registry;
mod system;
mod ui;

use eframe::egui;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([860.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Dual Apps Manager",
        options,
        Box::new(|_cc| Ok(Box::new(ui::AppState::new()))),
    )
}
