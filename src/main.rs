use eframe;
use eframe::Error;
use egui::Color32;
use image_sorter::app::ImageSorter;
fn main() -> Result<(), Error> {
    let legacy = std::env::args_os().any(|arg| arg == "--legacy");
    let options = eframe::NativeOptions {
        viewport: if legacy {
            egui::ViewportBuilder::default()
                .with_inner_size([1300., 1040.])
                .with_resizable(false)
        } else {
            egui::ViewportBuilder::default()
                .with_inner_size([1180., 740.])
                .with_min_inner_size([800., 540.])
        },
        ..Default::default()
    };
    eframe::run_native(
        "Image Sorter",
        options,
        Box::new(move |cc| {
            // This gives us image support:
            egui_extras::install_image_loaders(&cc.egui_ctx);
            // 下面的设置没用
            let mut visuals = egui::Visuals::light();
            visuals.extreme_bg_color = Color32::GRAY;
            cc.egui_ctx.set_visuals(visuals);

            if legacy {
                Ok(Box::new(ImageSorter::new(cc)))
            } else {
                let mut fonts = egui::FontDefinitions::default();
                if let Ok(data) =
                    std::fs::read("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc")
                {
                    let mut font = egui::FontData::from_owned(data);
                    font.index = 2;
                    fonts.font_data.insert("CJK".into(), font.into());
                    for list in fonts.families.values_mut() {
                        list.push("CJK".into());
                    }
                    cc.egui_ctx.set_fonts(fonts);
                }
                Ok(Box::new(image_sorter::editor::Editor::new()))
            }
        }),
    )
}
