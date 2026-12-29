//! Lumen Arch für Windows: Pläne öffnen und messen.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod dialogs;
mod icons;
mod plan;
mod store;
mod theme;

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};
use std::sync::Arc;

fn main() -> eframe::Result {
    lumen_arch_gpu::font::install();
    let files: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let icon = icon();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Lumen Arch")
        .with_app_id("LumenArch")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([860.0, 660.0])
        .with_drag_and_drop(true);
    if let Some(i) = icon {
        viewport = viewport.with_icon(i);
    }
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // Unter Windows immer DirectX 12: überall vorhanden, notfalls rechnet Windows selbst
    if cfg!(windows) {
        setup.instance_descriptor.backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::DX12);
    }
    setup.power_preference = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::HighPerformance);
    setup.device_descriptor = Arc::new(|a: &wgpu::Adapter| wgpu::DeviceDescriptor {
        label: Some("Lumen Arch"),
        required_features: a.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        required_limits: a.limits(),
        ..Default::default()
    });
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: egui_wgpu::WgpuConfiguration { wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup), ..Default::default() },
        ..Default::default()
    };
    eframe::run_native("Lumen Arch", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, files)))))
}

fn icon() -> Option<egui::IconData> {
    let mut r = png::Decoder::new(std::io::Cursor::new(app::LOGO)).read_info().ok()?;
    let mut rgba = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut rgba).ok()?;
    Some(egui::IconData { rgba, width: i.width, height: i.height })
}
