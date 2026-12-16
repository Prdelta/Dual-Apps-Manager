mod config;
mod discovery;
mod launcher;
mod profiles;
mod registry;

use eframe::egui;

struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Dual Apps Manager");
            ui.label("Gestor de aplicaciones duales — en construcción");
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Dual Apps Manager",
        options,
        Box::new(|_cc| Ok(Box::new(App))),
    )
}