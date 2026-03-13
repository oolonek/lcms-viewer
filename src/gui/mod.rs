mod panels;

use std::path::Path;

use eframe::egui;

use crate::data::mzml::load_run_from_path;
use crate::domain::{LoadedRun, TicTraceKind};

pub struct LcmsViewerApp {
    run: Result<LoadedRun, String>,
    selected_scan_ordinal: usize,
    tic_trace_kind: TicTraceKind,
}

impl LcmsViewerApp {
    pub fn load_sample() -> Self {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/example.mzML");
        match load_run_from_path(&path) {
            Ok(run) => {
                let selected_scan_ordinal = run
                    .first_ms1_ordinal()
                    .or_else(|| (!run.scans.is_empty()).then_some(0))
                    .unwrap_or_default();

                Self {
                    run: Ok(run),
                    selected_scan_ordinal,
                    tic_trace_kind: TicTraceKind::Ms1Only,
                }
            }
            Err(error) => Self {
                run: Err(error.to_string()),
                selected_scan_ordinal: 0,
                tic_trace_kind: TicTraceKind::Ms1Only,
            },
        }
    }

    fn set_selected_scan(&mut self, ordinal: usize) {
        self.selected_scan_ordinal = ordinal;
    }
}

impl eframe::App for LcmsViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let source_name = self
            .run
            .as_ref()
            .map(|run| run.source_name().to_owned())
            .unwrap_or_else(|_| "data/example.mzML".to_owned());

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("LC-MS Viewer");
                ui.separator();
                ui.label("Source:");
                ui.monospace(source_name);
            });
        });

        match &self.run {
            Ok(run) => {
                let mut sidebar_selection = None;
                egui::SidePanel::left("scan_sidebar")
                    .resizable(true)
                    .default_width(260.0)
                    .show(ctx, |ui| {
                        sidebar_selection =
                            panels::scan_sidebar(ui, run, self.selected_scan_ordinal);
                    });

                let mut plot_selection = None;
                egui::CentralPanel::default().show(ctx, |ui| {
                    plot_selection = panels::chromatogram_panel(
                        ui,
                        run,
                        self.selected_scan_ordinal,
                        &mut self.tic_trace_kind,
                    );
                    panels::spectrum_panel(ui, run, self.selected_scan_ordinal);
                });

                if let Some(next_selection) = sidebar_selection.or(plot_selection) {
                    self.set_selected_scan(next_selection);
                }
            }
            Err(error) => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading("Unable to load sample data");
                    ui.label(error);
                });
            }
        }
    }
}
