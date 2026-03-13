mod panels;

use std::path::Path;

use eframe::egui;
use egui_plot::PlotBounds;
use mzpeaks::Tolerance;

use crate::data::mzml::load_run_from_path;
use crate::domain::{ExtractedIonChromatogram, LoadedRun, MzRange, TicTraceKind};

#[derive(Default)]
pub(crate) struct PlotZoomState {
    pub bounds: Option<PlotBounds>,
    pub drag_start: Option<egui::Pos2>,
    pub drag_current: Option<egui::Pos2>,
}

#[derive(Default)]
pub(crate) struct HorizontalDragState {
    pub start: Option<egui::Pos2>,
    pub current: Option<egui::Pos2>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ChromatogramMode {
    Tic,
    Xic,
}

impl ChromatogramMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tic => "TIC",
            Self::Xic => "XIC",
        }
    }
}

pub(crate) struct XicState {
    pub trace: Option<ExtractedIonChromatogram>,
    pub range_min_input: String,
    pub range_max_input: String,
    pub center_input: String,
    pub ppm_input: String,
    pub error: Option<String>,
    pub drag_state: HorizontalDragState,
}

impl Default for XicState {
    fn default() -> Self {
        Self {
            trace: None,
            range_min_input: String::new(),
            range_max_input: String::new(),
            center_input: String::new(),
            ppm_input: "10".to_owned(),
            error: None,
            drag_state: HorizontalDragState::default(),
        }
    }
}

impl XicState {
    pub fn sync_with_scan_kind(&mut self, run: &LoadedRun, kind: TicTraceKind) {
        if let Some(trace) = &self.trace
            && trace.scan_kind != kind
        {
            self.trace = Some(run.extract_base_peak_chromatogram(kind, trace.window));
        }
    }

    pub fn activate_window(&mut self, run: &LoadedRun, kind: TicTraceKind, window: MzRange) {
        self.trace = Some(run.extract_base_peak_chromatogram(kind, window));
        self.range_min_input = format!("{:.6}", window.min_mz);
        self.range_max_input = format!("{:.6}", window.max_mz);
        self.center_input = format!("{:.6}", window.center());
        self.error = None;
    }

    pub fn clear(&mut self) {
        self.trace = None;
        self.error = None;
        self.drag_state = HorizontalDragState::default();
    }

    pub fn apply_range_inputs(
        &mut self,
        run: &LoadedRun,
        kind: TicTraceKind,
    ) -> Result<(), String> {
        let min_mz = parse_f64(&self.range_min_input, "m/z min")?;
        let max_mz = parse_f64(&self.range_max_input, "m/z max")?;
        let window = MzRange::new(min_mz, max_mz)
            .ok_or_else(|| "m/z range must have a positive width".to_owned())?;
        self.activate_window(run, kind, window);
        Ok(())
    }

    pub fn apply_center_ppm_inputs(
        &mut self,
        run: &LoadedRun,
        kind: TicTraceKind,
    ) -> Result<(), String> {
        let center = parse_f64(&self.center_input, "center m/z")?;
        let ppm = parse_positive_f64(&self.ppm_input, "ppm")?;
        let window = MzRange::from_center_tolerance(center, Tolerance::PPM(ppm))
            .ok_or_else(|| "unable to derive an XIC window from center m/z and ppm".to_owned())?;
        self.activate_window(run, kind, window);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PlotDockLayout {
    ChromatogramTop,
    ChromatogramBottom,
    ChromatogramLeft,
    ChromatogramRight,
}

impl PlotDockLayout {
    const ALL: [Self; 4] = [
        Self::ChromatogramTop,
        Self::ChromatogramBottom,
        Self::ChromatogramLeft,
        Self::ChromatogramRight,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::ChromatogramTop => "Chrom top / Spec bottom",
            Self::ChromatogramBottom => "Spec top / Chrom bottom",
            Self::ChromatogramLeft => "Chrom left / Spec right",
            Self::ChromatogramRight => "Spec left / Chrom right",
        }
    }
}

pub struct LcmsViewerApp {
    run: Result<LoadedRun, String>,
    selected_scan_ordinal: usize,
    chromatogram_mode: ChromatogramMode,
    tic_trace_kind: TicTraceKind,
    show_grid: bool,
    chromatogram_zoom: PlotZoomState,
    spectrum_zoom: PlotZoomState,
    xic_state: XicState,
    dock_layout: PlotDockLayout,
    chromatogram_detached: bool,
    spectrum_detached: bool,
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
                    chromatogram_mode: ChromatogramMode::Tic,
                    tic_trace_kind: TicTraceKind::Ms1Only,
                    show_grid: false,
                    chromatogram_zoom: PlotZoomState::default(),
                    spectrum_zoom: PlotZoomState::default(),
                    xic_state: XicState::default(),
                    dock_layout: PlotDockLayout::ChromatogramTop,
                    chromatogram_detached: false,
                    spectrum_detached: false,
                }
            }
            Err(error) => Self {
                run: Err(error.to_string()),
                selected_scan_ordinal: 0,
                chromatogram_mode: ChromatogramMode::Tic,
                tic_trace_kind: TicTraceKind::Ms1Only,
                show_grid: false,
                chromatogram_zoom: PlotZoomState::default(),
                spectrum_zoom: PlotZoomState::default(),
                xic_state: XicState::default(),
                dock_layout: PlotDockLayout::ChromatogramTop,
                chromatogram_detached: false,
                spectrum_detached: false,
            },
        }
    }

    fn set_selected_scan(&mut self, ordinal: usize) {
        if self.selected_scan_ordinal != ordinal {
            self.spectrum_zoom = PlotZoomState::default();
        }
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
                ui.separator();
                ui.label("Layout:");
                egui::ComboBox::from_id_salt("plot_layout")
                    .selected_text(self.dock_layout.label())
                    .show_ui(ui, |ui| {
                        for layout in PlotDockLayout::ALL {
                            ui.selectable_value(&mut self.dock_layout, layout, layout.label());
                        }
                    });
                ui.separator();
                ui.checkbox(&mut self.chromatogram_detached, "Detach chromatogram");
                ui.checkbox(&mut self.spectrum_detached, "Detach spectrum");
                ui.checkbox(&mut self.show_grid, "Grid");
            });
        });

        match &self.run {
            Ok(run) => {
                self.xic_state.sync_with_scan_kind(run, self.tic_trace_kind);

                let mut sidebar_selection = None;
                egui::SidePanel::left("scan_sidebar")
                    .resizable(true)
                    .default_width(260.0)
                    .show(ctx, |ui| {
                        sidebar_selection =
                            panels::scan_sidebar(ui, run, self.selected_scan_ordinal);
                    });

                let mut plot_selection = None;
                show_plot_workspace(
                    ctx,
                    run,
                    self.selected_scan_ordinal,
                    &mut self.chromatogram_mode,
                    &mut self.tic_trace_kind,
                    self.show_grid,
                    &mut self.chromatogram_zoom,
                    &mut self.spectrum_zoom,
                    &mut self.xic_state,
                    self.dock_layout,
                    &mut self.chromatogram_detached,
                    &mut self.spectrum_detached,
                    &mut plot_selection,
                );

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

fn show_plot_workspace(
    ctx: &egui::Context,
    run: &LoadedRun,
    selected_scan_ordinal: usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: &mut TicTraceKind,
    show_grid: bool,
    chromatogram_zoom: &mut PlotZoomState,
    spectrum_zoom: &mut PlotZoomState,
    xic_state: &mut XicState,
    dock_layout: PlotDockLayout,
    chromatogram_detached: &mut bool,
    spectrum_detached: &mut bool,
    plot_selection: &mut Option<usize>,
) {
    match (*chromatogram_detached, *spectrum_detached) {
        (false, false) => show_split_workspace(
            ctx,
            run,
            selected_scan_ordinal,
            chromatogram_mode,
            tic_trace_kind,
            show_grid,
            chromatogram_zoom,
            spectrum_zoom,
            xic_state,
            dock_layout,
            plot_selection,
        ),
        (false, true) => {
            egui::CentralPanel::default().show(ctx, |ui| {
                merge_selection(
                    plot_selection,
                    panels::chromatogram_panel(
                        ui,
                        run,
                        selected_scan_ordinal,
                        chromatogram_mode,
                        tic_trace_kind,
                        show_grid,
                        chromatogram_zoom,
                        xic_state,
                    ),
                );
            });
        }
        (true, false) => {
            egui::CentralPanel::default().show(ctx, |ui| {
                panels::spectrum_panel(
                    ui,
                    run,
                    selected_scan_ordinal,
                    spectrum_zoom,
                    chromatogram_mode,
                    *tic_trace_kind,
                    show_grid,
                    xic_state,
                );
            });
        }
        (true, true) => {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.heading("Plots Detached");
                    ui.label("Use the detached chromatogram and spectrum windows.");
                });
            });
        }
    }

    if *chromatogram_detached {
        egui::Window::new("Chromatogram")
            .id(egui::Id::new("chromatogram_window"))
            .resizable(true)
            .default_size([900.0, 320.0])
            .open(chromatogram_detached)
            .show(ctx, |ui| {
                merge_selection(
                    plot_selection,
                    panels::chromatogram_panel(
                        ui,
                        run,
                        selected_scan_ordinal,
                        chromatogram_mode,
                        tic_trace_kind,
                        show_grid,
                        chromatogram_zoom,
                        xic_state,
                    ),
                );
            });
    }

    if *spectrum_detached {
        egui::Window::new("Spectrum")
            .id(egui::Id::new("spectrum_window"))
            .resizable(true)
            .default_size([900.0, 440.0])
            .open(spectrum_detached)
            .show(ctx, |ui| {
                panels::spectrum_panel(
                    ui,
                    run,
                    selected_scan_ordinal,
                    spectrum_zoom,
                    chromatogram_mode,
                    *tic_trace_kind,
                    show_grid,
                    xic_state,
                );
            });
    }
}

fn show_split_workspace(
    ctx: &egui::Context,
    run: &LoadedRun,
    selected_scan_ordinal: usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: &mut TicTraceKind,
    show_grid: bool,
    chromatogram_zoom: &mut PlotZoomState,
    spectrum_zoom: &mut PlotZoomState,
    xic_state: &mut XicState,
    dock_layout: PlotDockLayout,
    plot_selection: &mut Option<usize>,
) {
    match dock_layout {
        PlotDockLayout::ChromatogramTop => {
            egui::TopBottomPanel::top("chromatogram_dock")
                .resizable(true)
                .default_height(300.0)
                .min_height(180.0)
                .show(ctx, |ui| {
                    merge_selection(
                        plot_selection,
                        panels::chromatogram_panel(
                            ui,
                            run,
                            selected_scan_ordinal,
                            chromatogram_mode,
                            tic_trace_kind,
                            show_grid,
                            chromatogram_zoom,
                            xic_state,
                        ),
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                panels::spectrum_panel(
                    ui,
                    run,
                    selected_scan_ordinal,
                    spectrum_zoom,
                    chromatogram_mode,
                    *tic_trace_kind,
                    show_grid,
                    xic_state,
                );
            });
        }
        PlotDockLayout::ChromatogramBottom => {
            egui::TopBottomPanel::bottom("chromatogram_dock")
                .resizable(true)
                .default_height(300.0)
                .min_height(180.0)
                .show(ctx, |ui| {
                    merge_selection(
                        plot_selection,
                        panels::chromatogram_panel(
                            ui,
                            run,
                            selected_scan_ordinal,
                            chromatogram_mode,
                            tic_trace_kind,
                            show_grid,
                            chromatogram_zoom,
                            xic_state,
                        ),
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                panels::spectrum_panel(
                    ui,
                    run,
                    selected_scan_ordinal,
                    spectrum_zoom,
                    chromatogram_mode,
                    *tic_trace_kind,
                    show_grid,
                    xic_state,
                );
            });
        }
        PlotDockLayout::ChromatogramLeft => {
            egui::SidePanel::left("chromatogram_dock")
                .resizable(true)
                .default_width(520.0)
                .min_width(320.0)
                .show(ctx, |ui| {
                    merge_selection(
                        plot_selection,
                        panels::chromatogram_panel(
                            ui,
                            run,
                            selected_scan_ordinal,
                            chromatogram_mode,
                            tic_trace_kind,
                            show_grid,
                            chromatogram_zoom,
                            xic_state,
                        ),
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                panels::spectrum_panel(
                    ui,
                    run,
                    selected_scan_ordinal,
                    spectrum_zoom,
                    chromatogram_mode,
                    *tic_trace_kind,
                    show_grid,
                    xic_state,
                );
            });
        }
        PlotDockLayout::ChromatogramRight => {
            egui::SidePanel::right("chromatogram_dock")
                .resizable(true)
                .default_width(520.0)
                .min_width(320.0)
                .show(ctx, |ui| {
                    merge_selection(
                        plot_selection,
                        panels::chromatogram_panel(
                            ui,
                            run,
                            selected_scan_ordinal,
                            chromatogram_mode,
                            tic_trace_kind,
                            show_grid,
                            chromatogram_zoom,
                            xic_state,
                        ),
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                panels::spectrum_panel(
                    ui,
                    run,
                    selected_scan_ordinal,
                    spectrum_zoom,
                    chromatogram_mode,
                    *tic_trace_kind,
                    show_grid,
                    xic_state,
                );
            });
        }
    }
}

fn merge_selection(target: &mut Option<usize>, candidate: Option<usize>) {
    if target.is_none() {
        *target = candidate;
    }
}

fn parse_f64(value: &str, label: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .map_err(|_| format!("unable to parse {}", label))
}

fn parse_positive_f64(value: &str, label: &str) -> Result<f64, String> {
    let parsed = parse_f64(value, label)?;
    if parsed > 0.0 {
        Ok(parsed)
    } else {
        Err(format!("{} must be > 0", label))
    }
}
