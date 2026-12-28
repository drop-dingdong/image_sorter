#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use egui::Color32;
use image_sorter::editor::Editor;

fn main() -> eframe::Result {
    for arg in std::env::args_os().skip(1) {
        if arg == "--version" || arg == "-V" {
            println!("Image Sorter {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        if arg == "--legacy" {
            eprintln!(
                "The --legacy interface has been removed. Start Image Sorter without this flag and use Export > Flat to copy and rename images."
            );
            std::process::exit(2);
        }
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180., 740.])
            .with_min_inner_size([800., 540.]),
        ..Default::default()
    };
    eframe::run_native(
        "Image Sorter",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            let mut visuals = egui::Visuals::light();
            visuals.extreme_bg_color = Color32::GRAY;
            cc.egui_ctx.set_visuals(visuals);

            Ok(Box::new(Editor::with_fonts(&cc.egui_ctx)))
        }),
    )
}
