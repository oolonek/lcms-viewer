mod panels;

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_file_dialog::FileDialog;
use egui_plot::PlotBounds;
use mzpeaks::Tolerance;

use crate::data::mzml::load_run_from_path;
use crate::domain::{FeatureQuery, LoadedRun, MzRange, TicTraceKind};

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RunDisplayMode {
    Overlay,
    Stacked,
}

impl RunDisplayMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overlay => "Overlay",
            Self::Stacked => "Stacked",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AnalysisTab {
    FeatureReport,
    QcSst,
}

impl AnalysisTab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::FeatureReport => "Feature Report",
            Self::QcSst => "QC / SST",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MainViewTab {
    Viewer,
    Analysis,
}

impl MainViewTab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Viewer => "Viewer",
            Self::Analysis => "Analysis",
        }
    }
}

pub(crate) struct XicState {
    pub window: Option<MzRange>,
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
            window: None,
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
    pub fn activate_window(&mut self, window: MzRange) {
        self.window = Some(window);
        self.range_min_input = format!("{:.6}", window.min_mz);
        self.range_max_input = format!("{:.6}", window.max_mz);
        self.center_input = format!("{:.6}", window.center());
        self.error = None;
    }

    pub fn clear(&mut self) {
        self.window = None;
        self.error = None;
        self.drag_state = HorizontalDragState::default();
    }

    pub fn apply_range_inputs(&mut self) -> Result<(), String> {
        let min_mz = parse_f64(&self.range_min_input, "m/z min")?;
        let max_mz = parse_f64(&self.range_max_input, "m/z max")?;
        let window = MzRange::new(min_mz, max_mz)
            .ok_or_else(|| "m/z range must have a positive width".to_owned())?;
        self.activate_window(window);
        Ok(())
    }

    pub fn apply_center_ppm_inputs(&mut self) -> Result<(), String> {
        let center = parse_f64(&self.center_input, "center m/z")?;
        let ppm = parse_positive_f64(&self.ppm_input, "ppm")?;
        let window = MzRange::from_center_tolerance(center, Tolerance::PPM(ppm))
            .ok_or_else(|| "unable to derive an XIC window from center m/z and ppm".to_owned())?;
        self.activate_window(window);
        Ok(())
    }
}

pub(crate) struct FeatureState {
    pub active_query: Option<FeatureQuery>,
    pub center_mz_input: String,
    pub ppm_input: String,
    pub rt_input: String,
    pub rt_tolerance_input: String,
    pub scan_kind: TicTraceKind,
    pub error: Option<String>,
}

impl Default for FeatureState {
    fn default() -> Self {
        Self {
            active_query: None,
            center_mz_input: String::new(),
            ppm_input: "10".to_owned(),
            rt_input: String::new(),
            rt_tolerance_input: "0.15".to_owned(),
            scan_kind: TicTraceKind::Ms1Only,
            error: None,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct QcFeature {
    pub label: String,
    pub query: FeatureQuery,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QcPlotScale {
    Raw,
    RelativePercentMax,
}

impl QcPlotScale {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Raw => "Raw height",
            Self::RelativePercentMax => "Relative %",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum QcRunLabelMode {
    SampleName,
    Timestamp,
}

impl QcRunLabelMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SampleName => "Sample name",
            Self::Timestamp => "Timestamp",
        }
    }
}

pub(crate) struct QcState {
    pub features: Vec<QcFeature>,
    pub label_input: String,
    pub center_mz_input: String,
    pub ppm_input: String,
    pub rt_input: String,
    pub rt_tolerance_input: String,
    pub scan_kind: TicTraceKind,
    pub plot_scale: QcPlotScale,
    pub run_label_mode: QcRunLabelMode,
    pub error: Option<String>,
}

impl Default for QcState {
    fn default() -> Self {
        Self {
            features: Vec::new(),
            label_input: String::new(),
            center_mz_input: String::new(),
            ppm_input: "10".to_owned(),
            rt_input: String::new(),
            rt_tolerance_input: "0.15".to_owned(),
            scan_kind: TicTraceKind::Ms1Only,
            plot_scale: QcPlotScale::RelativePercentMax,
            run_label_mode: QcRunLabelMode::SampleName,
            error: None,
        }
    }
}

impl QcState {
    pub fn add_feature_from_inputs(&mut self) -> Result<(), String> {
        let center_mz = parse_f64(&self.center_mz_input, "QC feature m/z")?;
        let ppm = parse_positive_f64(&self.ppm_input, "QC feature ppm")?;
        let rt = parse_f64(&self.rt_input, "QC feature RT")?;
        let rt_tolerance = parse_positive_f64(&self.rt_tolerance_input, "QC RT tolerance")?;
        let mz_range = MzRange::from_center_tolerance(center_mz, Tolerance::PPM(ppm))
            .ok_or_else(|| "unable to derive a QC feature m/z window".to_owned())?;
        let query = FeatureQuery::new(mz_range, rt, rt_tolerance)
            .ok_or_else(|| "QC feature RT tolerance must be > 0".to_owned())?;
        let label = if self.label_input.trim().is_empty() {
            query.label()
        } else {
            self.label_input.trim().to_owned()
        };
        self.features.push(QcFeature {
            label,
            query,
            enabled: true,
        });
        self.label_input.clear();
        self.error = None;
        Ok(())
    }

    pub fn add_feature_from_peak(&mut self, mz: f64, rt: f64) -> Result<(), String> {
        let ppm = parse_positive_f64(&self.ppm_input, "QC feature ppm")?;
        let rt_tolerance = parse_positive_f64(&self.rt_tolerance_input, "QC RT tolerance")?;
        let mz_range = MzRange::from_center_tolerance(mz, Tolerance::PPM(ppm))
            .ok_or_else(|| "unable to derive a QC feature m/z window".to_owned())?;
        let query = FeatureQuery::new(mz_range, rt, rt_tolerance)
            .ok_or_else(|| "QC feature RT tolerance must be > 0".to_owned())?;
        let label = format!("{:.4} @ {:.3}", mz, rt);
        self.features.push(QcFeature {
            label,
            query,
            enabled: true,
        });
        self.center_mz_input = format!("{:.6}", mz);
        self.rt_input = format!("{:.4}", rt);
        self.error = None;
        Ok(())
    }

    pub fn clear_features(&mut self) {
        self.features.clear();
        self.error = None;
    }
}

impl FeatureState {
    pub fn apply_inputs(&mut self) -> Result<(), String> {
        let center_mz = parse_f64(&self.center_mz_input, "feature m/z")?;
        let ppm = parse_positive_f64(&self.ppm_input, "feature ppm")?;
        let rt = parse_f64(&self.rt_input, "feature RT")?;
        let rt_tolerance = parse_positive_f64(&self.rt_tolerance_input, "feature RT tolerance")?;
        let mz_range = MzRange::from_center_tolerance(center_mz, Tolerance::PPM(ppm))
            .ok_or_else(|| "unable to derive a feature m/z window".to_owned())?;
        let query = FeatureQuery::new(mz_range, rt, rt_tolerance)
            .ok_or_else(|| "feature RT tolerance must be > 0".to_owned())?;
        self.active_query = Some(query);
        self.error = None;
        Ok(())
    }

    pub fn clear(&mut self) {
        self.active_query = None;
        self.error = None;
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

pub(crate) struct RunWorkspace {
    pub run: LoadedRun,
    pub selected_scan_ordinal: usize,
    pub spectrum_zoom: PlotZoomState,
    pub spectrum_context_peak: Option<(f64, f64)>,
    pub selected_ms2_scan_ordinal: Option<usize>,
    pub ms2_spectrum_zoom: PlotZoomState,
    pub visible: bool,
    pub include_in_qc: bool,
}

impl RunWorkspace {
    fn new(run: LoadedRun) -> Self {
        let selected_scan_ordinal = run
            .first_ms1_ordinal()
            .or_else(|| (!run.scans.is_empty()).then_some(0))
            .unwrap_or_default();
        Self {
            run,
            selected_scan_ordinal,
            spectrum_zoom: PlotZoomState::default(),
            spectrum_context_peak: None,
            selected_ms2_scan_ordinal: None,
            ms2_spectrum_zoom: PlotZoomState::default(),
            visible: true,
            include_in_qc: true,
        }
    }

    fn set_selected_scan(&mut self, ordinal: usize) {
        if self.selected_scan_ordinal != ordinal {
            self.spectrum_zoom = PlotZoomState::default();
            self.spectrum_context_peak = None;
            self.selected_ms2_scan_ordinal = None;
            self.ms2_spectrum_zoom = PlotZoomState::default();
        }
        self.selected_scan_ordinal = ordinal;
    }

    fn set_selected_ms2_scan(&mut self, ordinal: usize) {
        if self.selected_ms2_scan_ordinal != Some(ordinal) {
            self.ms2_spectrum_zoom = PlotZoomState::default();
        }
        self.selected_ms2_scan_ordinal = Some(ordinal);
    }
}

pub struct LcmsViewerApp {
    runs: Vec<RunWorkspace>,
    active_run_index: usize,
    load_path_input: String,
    load_error: Option<String>,
    file_dialog: FileDialog,
    chromatogram_mode: ChromatogramMode,
    tic_trace_kind: TicTraceKind,
    run_display_mode: RunDisplayMode,
    show_grid: bool,
    show_peak_labels: bool,
    ms2_match_ppm_input: String,
    chromatogram_zoom: PlotZoomState,
    xic_state: XicState,
    feature_state: FeatureState,
    qc_state: QcState,
    show_feature_panel: bool,
    main_view_tab: MainViewTab,
    analysis_tab: AnalysisTab,
    analysis_detached: bool,
    show_ms2_panel: bool,
    dock_layout: PlotDockLayout,
    chromatogram_detached: bool,
    spectrum_detached: bool,
}

impl LcmsViewerApp {
    pub fn load_sample() -> Self {
        let mut app = Self {
            runs: Vec::new(),
            active_run_index: 0,
            load_path_input: String::new(),
            load_error: None,
            file_dialog: new_file_dialog(),
            chromatogram_mode: ChromatogramMode::Tic,
            tic_trace_kind: TicTraceKind::Ms1Only,
            run_display_mode: RunDisplayMode::Overlay,
            show_grid: false,
            show_peak_labels: true,
            ms2_match_ppm_input: "20".to_owned(),
            chromatogram_zoom: PlotZoomState::default(),
            xic_state: XicState::default(),
            feature_state: FeatureState::default(),
            qc_state: QcState::default(),
            show_feature_panel: true,
            main_view_tab: MainViewTab::Viewer,
            analysis_tab: AnalysisTab::FeatureReport,
            analysis_detached: false,
            show_ms2_panel: true,
            dock_layout: PlotDockLayout::ChromatogramTop,
            chromatogram_detached: false,
            spectrum_detached: false,
        };

        let sample_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/example.mzML");
        if let Err(error) = app.try_add_run_from_path(sample_path) {
            app.load_error = Some(error);
        }
        app
    }

    fn active_workspace(&self) -> Option<&RunWorkspace> {
        self.runs.get(self.active_run_index)
    }

    fn try_add_run_from_path(&mut self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        match load_run_from_path(path) {
            Ok(run) => {
                self.runs.push(RunWorkspace::new(run));
                self.active_run_index = self.runs.len().saturating_sub(1);
                self.chromatogram_zoom = PlotZoomState::default();
                Ok(())
            }
            Err(error) => Err(format!("{}: {}", path.display(), error)),
        }
    }

    fn handle_path_load(&mut self) {
        let paths = parse_path_list(&self.load_path_input);
        if paths.is_empty() {
            self.load_error = Some("path is empty".to_owned());
            return;
        }

        let mut loaded_any = false;
        let mut errors = Vec::new();
        for path in paths {
            match self.try_add_run_from_path(&path) {
                Ok(()) => loaded_any = true,
                Err(error) => errors.push(error),
            }
        }

        self.load_error = if errors.is_empty() {
            None
        } else {
            Some(errors.join("\n"))
        };

        if loaded_any {
            self.chromatogram_zoom = PlotZoomState::default();
            self.load_path_input.clear();
        }
    }
}

impl eframe::App for LcmsViewerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.file_dialog.update(ctx);
        if let Some(paths) = self.file_dialog.take_picked_multiple() {
            self.load_path_input = paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join("\n");
            self.handle_path_load();
        }

        let active_source_name = self
            .active_workspace()
            .map(|workspace| workspace.run.source_name().to_owned())
            .unwrap_or_else(|| "No run loaded".to_owned());
        let ms2_match_tolerance = parse_positive_f64(&self.ms2_match_ppm_input, "MS2 ppm")
            .ok()
            .map(Tolerance::PPM);
        let ms2_tolerance_error = ms2_match_tolerance
            .is_none()
            .then_some("MS2 ppm must be > 0".to_owned());

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("LC-MS Viewer");
                ui.separator();
                ui.label("Active:");
                ui.monospace(active_source_name);
                ui.separator();
                ui.label("Load mzML:");
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.load_path_input)
                        .desired_width(420.0)
                        .desired_rows(1)
                        .hint_text("One .mzML path per line"),
                );
                let enter_pressed =
                    response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if ui.button("Load").clicked() || enter_pressed {
                    self.handle_path_load();
                }
                if ui.button("Browse").clicked() {
                    self.file_dialog.pick_multiple();
                }
                ui.separator();
                ui.label("View:");
                ui.selectable_value(
                    &mut self.main_view_tab,
                    MainViewTab::Viewer,
                    MainViewTab::Viewer.label(),
                );
                if self.show_feature_panel {
                    ui.selectable_value(
                        &mut self.main_view_tab,
                        MainViewTab::Analysis,
                        MainViewTab::Analysis.label(),
                    );
                }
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
                ui.label("Runs:");
                ui.selectable_value(
                    &mut self.run_display_mode,
                    RunDisplayMode::Overlay,
                    RunDisplayMode::Overlay.label(),
                );
                ui.selectable_value(
                    &mut self.run_display_mode,
                    RunDisplayMode::Stacked,
                    RunDisplayMode::Stacked.label(),
                );
                ui.separator();
                ui.checkbox(&mut self.chromatogram_detached, "Detach chromatogram");
                ui.checkbox(&mut self.spectrum_detached, "Detach spectrum");
                ui.checkbox(&mut self.show_ms2_panel, "MS2 panel");
                ui.checkbox(&mut self.show_feature_panel, "Analysis panel");
                ui.checkbox(&mut self.analysis_detached, "Detach analysis");
                ui.checkbox(&mut self.show_peak_labels, "Peak labels");
                ui.label("MS2 ppm:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.ms2_match_ppm_input).desired_width(56.0),
                );
                ui.checkbox(&mut self.show_grid, "Grid");
            });

            if let Some(error) = &self.load_error {
                ui.colored_label(egui::Color32::from_rgb(180, 64, 32), error);
            }
            if let Some(error) = &ms2_tolerance_error {
                ui.colored_label(egui::Color32::from_rgb(180, 64, 32), error);
            }
        });

        if self.runs.is_empty() {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("No mzML file loaded");
                ui.label("Enter a path to an .mzML file or use Browse.");
            });
            return;
        }

        if self.active_run_index >= self.runs.len() {
            self.active_run_index = self.runs.len().saturating_sub(1);
        }

        egui::SidePanel::left("run_sidebar")
            .resizable(true)
            .default_width(300.0)
            .show(ctx, |ui| {
                panels::run_sidebar(ui, &mut self.runs, &mut self.active_run_index);
            });

        if self.runs.is_empty() {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("No mzML file loaded");
                ui.label("Use Load or Browse to add one or more runs.");
            });
            return;
        }

        if self.active_run_index >= self.runs.len() {
            self.active_run_index = self.runs.len().saturating_sub(1);
        }

        if self.show_ms2_panel && self.main_view_tab == MainViewTab::Viewer {
            egui::SidePanel::right("ms2_panel")
                .resizable(true)
                .default_width(430.0)
                .min_width(300.0)
                .show(ctx, |ui| {
                    if let Some(active_workspace) = self.runs.get_mut(self.active_run_index) {
                        if panels::ms2_spectrum_panel(
                            ui,
                            active_workspace,
                            self.active_run_index,
                            self.show_grid,
                            self.show_peak_labels,
                        ) {
                            self.show_ms2_panel = false;
                        }
                    }
                });
        }

        if self.show_feature_panel && self.analysis_detached {
            egui::Window::new("Analysis")
                .id(egui::Id::new("analysis_window"))
                .resizable(true)
                .default_size([980.0, 360.0])
                .open(&mut self.analysis_detached)
                .show(ctx, |ui| {
                    panels::analysis_panel(
                        ui,
                        &self.runs,
                        self.active_run_index,
                        &mut self.analysis_tab,
                        &mut self.feature_state,
                        &mut self.qc_state,
                        self.show_grid,
                    );
                });
        }

        match self.main_view_tab {
            MainViewTab::Viewer => show_plot_workspace(
                ctx,
                &mut self.runs,
                &mut self.active_run_index,
                &mut self.chromatogram_mode,
                &mut self.tic_trace_kind,
                self.run_display_mode,
                self.show_grid,
                self.show_peak_labels,
                ms2_match_tolerance,
                &mut self.chromatogram_zoom,
                &mut self.xic_state,
                &mut self.qc_state,
                &mut self.show_ms2_panel,
                self.dock_layout,
                &mut self.chromatogram_detached,
                &mut self.spectrum_detached,
            ),
            MainViewTab::Analysis => {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if self.show_feature_panel && !self.analysis_detached {
                        panels::analysis_panel(
                            ui,
                            &self.runs,
                            self.active_run_index,
                            &mut self.analysis_tab,
                            &mut self.feature_state,
                            &mut self.qc_state,
                            self.show_grid,
                        );
                    } else if self.show_feature_panel && self.analysis_detached {
                        ui.heading("Analysis Detached");
                        ui.label("Use the detached Analysis window.");
                    } else {
                        ui.heading("Analysis Hidden");
                        ui.label("Enable `Analysis panel` in the toolbar to show analysis tabs.");
                    }
                });
            }
        }
    }
}

fn show_plot_workspace(
    ctx: &egui::Context,
    runs: &mut [RunWorkspace],
    active_run_index: &mut usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: &mut TicTraceKind,
    run_display_mode: RunDisplayMode,
    show_grid: bool,
    show_peak_labels: bool,
    ms2_match_tolerance: Option<Tolerance>,
    chromatogram_zoom: &mut PlotZoomState,
    xic_state: &mut XicState,
    qc_state: &mut QcState,
    show_ms2_panel: &mut bool,
    dock_layout: PlotDockLayout,
    chromatogram_detached: &mut bool,
    spectrum_detached: &mut bool,
) {
    match (*chromatogram_detached, *spectrum_detached) {
        (false, false) => show_split_workspace(
            ctx,
            runs,
            active_run_index,
            chromatogram_mode,
            tic_trace_kind,
            run_display_mode,
            show_grid,
            show_peak_labels,
            ms2_match_tolerance,
            chromatogram_zoom,
            xic_state,
            qc_state,
            show_ms2_panel,
            dock_layout,
        ),
        (false, true) => {
            egui::CentralPanel::default().show(ctx, |ui| {
                let _ = panels::chromatogram_panel(
                    ui,
                    runs,
                    active_run_index,
                    chromatogram_mode,
                    tic_trace_kind,
                    run_display_mode,
                    show_grid,
                    show_peak_labels,
                    chromatogram_zoom,
                    xic_state,
                );
            });
        }
        (true, false) => {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(active_workspace) = runs.get_mut(*active_run_index) {
                    panels::spectrum_panel(
                        ui,
                        active_workspace,
                        *active_run_index,
                        chromatogram_mode,
                        *tic_trace_kind,
                        show_grid,
                        show_peak_labels,
                        ms2_match_tolerance,
                        xic_state,
                        qc_state,
                        show_ms2_panel,
                    );
                }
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
            .default_size([960.0, 340.0])
            .open(chromatogram_detached)
            .show(ctx, |ui| {
                let _ = panels::chromatogram_panel(
                    ui,
                    runs,
                    active_run_index,
                    chromatogram_mode,
                    tic_trace_kind,
                    run_display_mode,
                    show_grid,
                    show_peak_labels,
                    chromatogram_zoom,
                    xic_state,
                );
            });
    }

    if *spectrum_detached {
        egui::Window::new("Spectrum")
            .id(egui::Id::new("spectrum_window"))
            .resizable(true)
            .default_size([960.0, 440.0])
            .open(spectrum_detached)
            .show(ctx, |ui| {
                if let Some(active_workspace) = runs.get_mut(*active_run_index) {
                    panels::spectrum_panel(
                        ui,
                        active_workspace,
                        *active_run_index,
                        chromatogram_mode,
                        *tic_trace_kind,
                        show_grid,
                        show_peak_labels,
                        ms2_match_tolerance,
                        xic_state,
                        qc_state,
                        show_ms2_panel,
                    );
                }
            });
    }
}

fn show_split_workspace(
    ctx: &egui::Context,
    runs: &mut [RunWorkspace],
    active_run_index: &mut usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: &mut TicTraceKind,
    run_display_mode: RunDisplayMode,
    show_grid: bool,
    show_peak_labels: bool,
    ms2_match_tolerance: Option<Tolerance>,
    chromatogram_zoom: &mut PlotZoomState,
    xic_state: &mut XicState,
    qc_state: &mut QcState,
    show_ms2_panel: &mut bool,
    dock_layout: PlotDockLayout,
) {
    match dock_layout {
        PlotDockLayout::ChromatogramTop => {
            egui::TopBottomPanel::top("chromatogram_dock")
                .resizable(true)
                .default_height(300.0)
                .min_height(180.0)
                .show(ctx, |ui| {
                    let _ = panels::chromatogram_panel(
                        ui,
                        runs,
                        active_run_index,
                        chromatogram_mode,
                        tic_trace_kind,
                        run_display_mode,
                        show_grid,
                        show_peak_labels,
                        chromatogram_zoom,
                        xic_state,
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(active_workspace) = runs.get_mut(*active_run_index) {
                    panels::spectrum_panel(
                        ui,
                        active_workspace,
                        *active_run_index,
                        chromatogram_mode,
                        *tic_trace_kind,
                        show_grid,
                        show_peak_labels,
                        ms2_match_tolerance,
                        xic_state,
                        qc_state,
                        show_ms2_panel,
                    );
                }
            });
        }
        PlotDockLayout::ChromatogramBottom => {
            egui::TopBottomPanel::bottom("chromatogram_dock")
                .resizable(true)
                .default_height(300.0)
                .min_height(180.0)
                .show(ctx, |ui| {
                    let _ = panels::chromatogram_panel(
                        ui,
                        runs,
                        active_run_index,
                        chromatogram_mode,
                        tic_trace_kind,
                        run_display_mode,
                        show_grid,
                        show_peak_labels,
                        chromatogram_zoom,
                        xic_state,
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(active_workspace) = runs.get_mut(*active_run_index) {
                    panels::spectrum_panel(
                        ui,
                        active_workspace,
                        *active_run_index,
                        chromatogram_mode,
                        *tic_trace_kind,
                        show_grid,
                        show_peak_labels,
                        ms2_match_tolerance,
                        xic_state,
                        qc_state,
                        show_ms2_panel,
                    );
                }
            });
        }
        PlotDockLayout::ChromatogramLeft => {
            egui::SidePanel::left("chromatogram_dock")
                .resizable(true)
                .default_width(540.0)
                .min_width(320.0)
                .show(ctx, |ui| {
                    let _ = panels::chromatogram_panel(
                        ui,
                        runs,
                        active_run_index,
                        chromatogram_mode,
                        tic_trace_kind,
                        run_display_mode,
                        show_grid,
                        show_peak_labels,
                        chromatogram_zoom,
                        xic_state,
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(active_workspace) = runs.get_mut(*active_run_index) {
                    panels::spectrum_panel(
                        ui,
                        active_workspace,
                        *active_run_index,
                        chromatogram_mode,
                        *tic_trace_kind,
                        show_grid,
                        show_peak_labels,
                        ms2_match_tolerance,
                        xic_state,
                        qc_state,
                        show_ms2_panel,
                    );
                }
            });
        }
        PlotDockLayout::ChromatogramRight => {
            egui::SidePanel::right("chromatogram_dock")
                .resizable(true)
                .default_width(540.0)
                .min_width(320.0)
                .show(ctx, |ui| {
                    let _ = panels::chromatogram_panel(
                        ui,
                        runs,
                        active_run_index,
                        chromatogram_mode,
                        tic_trace_kind,
                        run_display_mode,
                        show_grid,
                        show_peak_labels,
                        chromatogram_zoom,
                        xic_state,
                    );
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                if let Some(active_workspace) = runs.get_mut(*active_run_index) {
                    panels::spectrum_panel(
                        ui,
                        active_workspace,
                        *active_run_index,
                        chromatogram_mode,
                        *tic_trace_kind,
                        show_grid,
                        show_peak_labels,
                        ms2_match_tolerance,
                        xic_state,
                        qc_state,
                        show_ms2_panel,
                    );
                }
            });
        }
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

fn parse_path_list(value: &str) -> Vec<PathBuf> {
    value
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn new_file_dialog() -> FileDialog {
    FileDialog::new()
        .title("Select mzML files")
        .add_file_filter_extensions("mzML", vec!["mzML", "mzml"])
        .default_file_filter("mzML")
}
