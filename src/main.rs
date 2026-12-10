use velopad::platform::macos_bridge;
use velopad::ui::app::VeloPadApp;
use std::path::PathBuf;

const APP_ICON_PNG: &[u8] = include_bytes!("../macos/app_icon_128.png");

fn main() -> eframe::Result<()> {
    // Install macOS Finder Apple Event (kAEOpenDocuments) & NSServices handler
    // BEFORE launching the winit/eframe event loop so cold-launch Finder opens are captured!
    macos_bridge::install_open_handler();

    let initial_paths: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|arg| {
            let s = arg.to_string_lossy();
            !s.starts_with("-psn_")
        })
        .map(PathBuf::from)
        .collect();

    let saved_settings = velopad::storage::config::load_settings();
    let initial_size = match saved_settings.window_size {
        Some([w, h]) if w.is_finite() && h.is_finite() && w >= 720.0 && h >= 480.0 => {
            [w.min(8192.0), h.min(8192.0)]
        }
        _ => [1360.0, 860.0],
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("VeloPad")
        .with_inner_size(initial_size)
        .with_min_inner_size([720.0, 480.0])
        .with_drag_and_drop(true);

    if let Some([x, y]) = saved_settings.window_pos {
        if x.is_finite() && y.is_finite() && x.abs() < 16384.0 && y.abs() < 16384.0 {
            viewport = viewport.with_position([x, y]);
        }
    }
    if saved_settings.window_maximized {
        viewport = viewport.with_maximized(true);
    }

    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON_PNG) {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "VeloPad",
        native_options,
        Box::new(move |cc| Ok(Box::new(VeloPadApp::new(cc, initial_paths)))),
    )
}
