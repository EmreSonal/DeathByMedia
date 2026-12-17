#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod theme;
mod ui;

use death_by_media::{
    process::ToolLocator,
    queue::Queue,
    store::{self, StateStore},
};

fn main() {
    if let Err(error) = launch() {
        let message = format!("{error:#}");
        eprintln!("{message}");
        let _ = std::fs::create_dir_all(store::data_folder());
        let _ = std::fs::write(store::data_folder().join("startup-errors.log"), &message);
        if !std::env::args().any(|a| a == "--smoke-test") {
            rfd::MessageDialog::new()
                .set_title("Death By Media could not start")
                .set_description(&message)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        std::process::exit(1);
    }
}

fn launch() -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let tools = ToolLocator {
        bundled: exe.parent().unwrap().join("Tools"),
        override_folder: String::new(),
    };
    let queue = Queue::open(StateStore::open(store::data_folder())?, tools.clone())?;
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png"))?.to_rgba8();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size(if std::env::args().any(|a| a == "--smoke-minimum") {
                [1120.0, 720.0]
            } else {
                [1320.0, 880.0]
            })
            .with_min_inner_size([1120.0, 720.0])
            .with_decorations(false)
            .with_icon(eframe::egui::IconData {
                width: icon.width(),
                height: icon.height(),
                rgba: icon.into_raw(),
            }),
        ..Default::default()
    };
    eframe::run_native(
        "Death By Media",
        options,
        Box::new(move |cc| Ok(Box::new(ui::MediaApp::new(cc, queue, tools)))),
    )
    .map_err(|e| anyhow::anyhow!("Could not open the desktop window: {e}"))
}
