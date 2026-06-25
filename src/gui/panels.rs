use eframe::egui::{self, Align2, Color32, PointerButton, RichText, Stroke, TextStyle};
use egui_plot::{
    BoxElem, BoxPlot, BoxSpread, Legend, Line, Plot, PlotBounds, PlotPoint, PlotResponse, Points,
};
use mzdata::{meta::MSDataFileMetadata, spectrum::SpectrumLike};

use crate::domain::{FeatureMeasurement, MzRange, TicTraceKind};
use crate::gui::{
    AnalysisTab, ChromatogramMode, FeatureState, HorizontalDragState, PlotZoomState, QcPlotScale,
    QcRunLabelMode, QcState, RunDisplayMode, RunWorkspace, XicState,
};

const RUN_COLORS: [Color32; 8] = [
    Color32::from_rgb(18, 124, 168),
    Color32::from_rgb(214, 137, 16),
    Color32::from_rgb(196, 74, 41),
    Color32::from_rgb(62, 145, 77),
    Color32::from_rgb(145, 95, 168),
    Color32::from_rgb(198, 187, 35),
    Color32::from_rgb(72, 78, 160),
    Color32::from_rgb(194, 96, 140),
];
const CHROMATOGRAM_LABEL_COUNT: usize = 3;
const SPECTRUM_LABEL_COUNT: usize = 8;

struct RunTrace {
    run_index: usize,
    label: String,
    color: Color32,
    scan_ordinals: Vec<usize>,
    raw_points: Vec<[f64; 2]>,
    plot_points: Vec<[f64; 2]>,
    selected_plot_point: Option<[f64; 2]>,
    baseline_y: f64,
    is_active: bool,
}

pub fn run_sidebar(ui: &mut egui::Ui, runs: &mut Vec<RunWorkspace>, active_run_index: &mut usize) {
    ui.heading("Runs");
    if runs.is_empty() {
        ui.label("No runs loaded.");
        return;
    }

    let mut remove_index = None;
    egui::ScrollArea::vertical()
        .max_height(180.0)
        .show(ui, |ui| {
            for (index, workspace) in runs.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let label = format!(
                        "{}  ({})",
                        workspace.run.display_name, workspace.run.metrics.total_scans
                    );
                    if ui
                        .selectable_label(index == *active_run_index, label)
                        .clicked()
                    {
                        *active_run_index = index;
                    }
                    ui.checkbox(&mut workspace.include_in_qc, "QC");
                    if ui.small_button("Remove").clicked() {
                        remove_index = Some(index);
                    }
                });
            }
        });

    if let Some(index) = remove_index {
        runs.remove(index);
        if runs.is_empty() {
            *active_run_index = 0;
            return;
        }
        if *active_run_index > index {
            *active_run_index -= 1;
        } else if *active_run_index >= runs.len() {
            *active_run_index = runs.len().saturating_sub(1);
        }
    }

    let Some(workspace) = runs.get_mut(*active_run_index) else {
        return;
    };
    let source_name = workspace.run.source_name().to_owned();
    let total_scans = workspace.run.metrics.total_scans;
    let ms1_scans = workspace.run.metrics.ms1_scans;
    let msn_scans = workspace.run.metrics.msn_scans;
    let has_native_tic = workspace.run.chromatogram.is_some();
    let rt_range_minutes = workspace.run.metrics.rt_range_minutes;
    let run_id = workspace
        .run
        .metadata
        .run_description()
        .and_then(|run_description| run_description.id.as_deref())
        .map(str::to_owned);
    let scan_rows = workspace
        .run
        .scans
        .iter()
        .enumerate()
        .filter_map(|(ordinal, scan)| {
            let summary = workspace.run.scan_summary(ordinal)?;
            Some((
                ordinal,
                format!(
                    "#{:04}  MS{}  {:.2} min  TIC {:.2e}",
                    ordinal,
                    scan.ms_level(),
                    scan.start_time(),
                    summary.tic
                ),
            ))
        })
        .collect::<Vec<_>>();

    ui.separator();
    ui.heading("Active Run");
    ui.label(format!("Source file: {}", source_name));
    ui.label(format!("Total scans: {}", total_scans));
    ui.label(format!("MS1 scans: {}", ms1_scans));
    ui.label(format!("MSn scans: {}", msn_scans));
    ui.label(format!(
        "Native TIC in file: {}",
        if has_native_tic { "yes" } else { "no" }
    ));
    if let Some((rt_min, rt_max)) = rt_range_minutes {
        ui.label(format!("RT range: {:.2} - {:.2} min", rt_min, rt_max));
    }
    if let Some(run_id) = run_id {
        ui.label(format!("Run ID: {}", run_id));
    }

    ui.separator();
    ui.heading("Scans");
    egui::ScrollArea::vertical().show(ui, |ui| {
        for (ordinal, label) in &scan_rows {
            if ui
                .selectable_label(*ordinal == workspace.selected_scan_ordinal, label)
                .clicked()
            {
                workspace.set_selected_scan(*ordinal);
            }
        }
    });
}

pub fn analysis_panel(
    ui: &mut egui::Ui,
    runs: &[RunWorkspace],
    active_run_index: usize,
    analysis_tab: &mut AnalysisTab,
    feature_state: &mut FeatureState,
    qc_state: &mut QcState,
    show_grid: bool,
) {
    ui.horizontal(|ui| {
        ui.heading("Analysis");
        ui.separator();
        ui.selectable_value(
            analysis_tab,
            AnalysisTab::FeatureReport,
            AnalysisTab::FeatureReport.label(),
        );
        ui.selectable_value(analysis_tab, AnalysisTab::QcSst, AnalysisTab::QcSst.label());
    });
    ui.separator();

    match *analysis_tab {
        AnalysisTab::FeatureReport => {
            feature_report_tab(ui, runs, active_run_index, feature_state, show_grid)
        }
        AnalysisTab::QcSst => qc_sst_panel(ui, runs, active_run_index, qc_state, show_grid),
    }
}

fn feature_report_tab(
    ui: &mut egui::Ui,
    runs: &[RunWorkspace],
    active_run_index: usize,
    feature_state: &mut FeatureState,
    show_grid: bool,
) {
    ui.heading("Feature Report");
    ui.label("Quantify a feature by m/z and RT tolerance across all loaded runs.");

    ui.horizontal_wrapped(|ui| {
        ui.label("m/z");
        ui.add(egui::TextEdit::singleline(&mut feature_state.center_mz_input).desired_width(90.0));
        ui.label("ppm");
        ui.add(egui::TextEdit::singleline(&mut feature_state.ppm_input).desired_width(56.0));
        ui.label("RT");
        ui.add(egui::TextEdit::singleline(&mut feature_state.rt_input).desired_width(72.0));
        ui.label("RT tol");
        ui.add(
            egui::TextEdit::singleline(&mut feature_state.rt_tolerance_input).desired_width(64.0),
        );
        ui.label("Scans:");
        ui.selectable_value(
            &mut feature_state.scan_kind,
            TicTraceKind::AllScans,
            TicTraceKind::AllScans.label(),
        );
        ui.selectable_value(
            &mut feature_state.scan_kind,
            TicTraceKind::Ms1Only,
            TicTraceKind::Ms1Only.label(),
        );
        if ui.button("Use selected RT").clicked()
            && let Some(workspace) = runs.get(active_run_index)
            && let Some(scan) = workspace.run.scan(workspace.selected_scan_ordinal)
        {
            feature_state.rt_input = format!("{:.4}", scan.start_time());
        }
        if ui.button("Quantify").clicked() {
            if let Err(error) = feature_state.apply_inputs() {
                feature_state.error = Some(error);
            }
        }
        if ui.button("Clear").clicked() {
            feature_state.clear();
        }
    });

    if let Some(error) = &feature_state.error {
        ui.colored_label(Color32::from_rgb(180, 64, 32), error);
    }

    if let Some(query) = feature_state.active_query {
        ui.label(format!("Active feature: {}", query.label()));

        let measurements = runs
            .iter()
            .enumerate()
            .map(|(run_index, workspace)| {
                (
                    run_index,
                    workspace.run.display_name.clone(),
                    workspace
                        .run
                        .quantify_feature(feature_state.scan_kind, query),
                )
            })
            .collect::<Vec<_>>();

        if !measurements.is_empty() {
            let max_height = measurements
                .iter()
                .fold(0.0_f64, |acc, (_, _, measurement)| {
                    acc.max(measurement.peak_height)
                });
            let max_area = measurements
                .iter()
                .fold(0.0_f64, |acc, (_, _, measurement)| {
                    acc.max(measurement.peak_area)
                });

            egui::ScrollArea::vertical()
                .max_height(110.0)
                .show(ui, |ui| {
                    egui::Grid::new("feature_measurements_grid")
                        .striped(true)
                        .show(ui, |ui| {
                            ui.strong("Run");
                            ui.strong("Apex RT");
                            ui.strong("Match RT");
                            ui.strong("Height");
                            ui.strong("Match H");
                            ui.strong("Area");
                            ui.strong("Height %");
                            ui.strong("Area %");
                            ui.strong("Pts");
                            ui.end_row();

                            for (_, label, measurement) in &measurements {
                                ui.label(label);
                                ui.label(
                                    measurement
                                        .apex_rt_minutes
                                        .map(|rt| format!("{:.3}", rt))
                                        .unwrap_or_else(|| "-".to_owned()),
                                );
                                ui.label(
                                    measurement
                                        .matched_rt_minutes
                                        .map(|rt| format!("{:.3}", rt))
                                        .unwrap_or_else(|| "-".to_owned()),
                                );
                                ui.label(format!("{:.3e}", measurement.peak_height));
                                ui.label(format!("{:.3e}", measurement.matched_peak_height));
                                ui.label(format!("{:.3e}", measurement.peak_area));
                                ui.label(relative_percent(measurement.peak_height, max_height));
                                ui.label(relative_percent(measurement.peak_area, max_area));
                                ui.label(measurement.point_count.to_string());
                                ui.end_row();
                            }
                        });
                });

            ui.add_space(8.0);
            ui.label(
                "Relative feature intensity distribution inside the RT window (% of strongest run apex).",
            );
            feature_boxplot(ui, &measurements, show_grid);
        }
    } else {
        ui.label("Enter a feature definition and click Quantify.");
    }
}

pub fn chromatogram_panel(
    ui: &mut egui::Ui,
    runs: &mut [RunWorkspace],
    active_run_index: &mut usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: &mut TicTraceKind,
    run_display_mode: RunDisplayMode,
    show_grid: bool,
    show_peak_labels: bool,
    zoom_state: &mut PlotZoomState,
    xic_state: &mut XicState,
) {
    ui.heading("Chromatogram");
    ui.horizontal(|ui| {
        ui.label("Trace:");
        ui.selectable_value(
            chromatogram_mode,
            ChromatogramMode::Tic,
            ChromatogramMode::Tic.label(),
        );
        ui.selectable_value(
            chromatogram_mode,
            ChromatogramMode::Xic,
            ChromatogramMode::Xic.label(),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Scans:");
        ui.selectable_value(
            tic_trace_kind,
            TicTraceKind::AllScans,
            TicTraceKind::AllScans.label(),
        );
        ui.selectable_value(
            tic_trace_kind,
            TicTraceKind::Ms1Only,
            TicTraceKind::Ms1Only.label(),
        );
        ui.separator();
        ui.label(format!("Display: {}", run_display_mode.label()));
    });

    if *chromatogram_mode == ChromatogramMode::Xic {
        ui.group(|ui| {
            ui.label("XIC uses the base peak intensity inside the selected m/z window.");
            ui.horizontal_wrapped(|ui| {
                ui.label("m/z min");
                ui.add(
                    egui::TextEdit::singleline(&mut xic_state.range_min_input).desired_width(90.0),
                );
                ui.label("m/z max");
                ui.add(
                    egui::TextEdit::singleline(&mut xic_state.range_max_input).desired_width(90.0),
                );
                if ui.button("Apply range").clicked() {
                    match xic_state.apply_range_inputs() {
                        Ok(()) => zoom_state.bounds = None,
                        Err(err) => xic_state.error = Some(err),
                    }
                }
                if ui.button("Clear XIC").clicked() {
                    xic_state.clear();
                    *chromatogram_mode = ChromatogramMode::Tic;
                    zoom_state.bounds = None;
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("center m/z");
                ui.add(egui::TextEdit::singleline(&mut xic_state.center_input).desired_width(90.0));
                ui.label("ppm");
                ui.add(egui::TextEdit::singleline(&mut xic_state.ppm_input).desired_width(60.0));
                if ui.button("Apply mass ± ppm").clicked() {
                    match xic_state.apply_center_ppm_inputs() {
                        Ok(()) => zoom_state.bounds = None,
                        Err(err) => xic_state.error = Some(err),
                    }
                }
            });
            if let Some(window) = xic_state.window {
                ui.label(format!("Active XIC: {}", window.label()));
            } else {
                ui.label("No active XIC. Enter a range or Shift-drag in the spectrum.");
            }
            if let Some(error) = &xic_state.error {
                ui.colored_label(Color32::from_rgb(180, 64, 32), error);
            }
        });
    }
    ui.label(
        "Click the nearest trace point to select its scan. Drag a rectangle to zoom. Double-click to reset.",
    );

    let traces = build_run_traces(
        runs,
        *active_run_index,
        *chromatogram_mode,
        *tic_trace_kind,
        run_display_mode,
        xic_state.window,
    );

    let active_trace = traces.iter().find(|trace| trace.is_active);
    let selected_rt_marker = runs.get(*active_run_index).and_then(|active_workspace| {
        let scan = active_workspace
            .run
            .scan(active_workspace.selected_scan_ordinal)?;
        let trace = active_trace?;
        let point = trace.selected_plot_point?;
        Some((
            scan.start_time(),
            PlotPoint::new(point[0], point[1]),
            trace.color,
        ))
    });
    let all_plot_points = traces
        .iter()
        .flat_map(|trace| trace.plot_points.iter().copied())
        .collect::<Vec<_>>();
    let full_bounds = points_bounds(&all_plot_points, true);
    let zoom_bounds = zoom_state.bounds.or(full_bounds);
    let plot_height = ui.available_height().max(180.0);
    let plot_response = locked_zoom_plot("chromatogram_plot", plot_height, show_grid)
        .legend(Legend::default())
        .show(ui, |plot_ui| {
            if let Some(bounds) = zoom_bounds {
                plot_ui.set_auto_bounds(false);
                plot_ui.set_plot_bounds(bounds);
            } else {
                plot_ui.set_auto_bounds(true);
            }

            for trace in &traces {
                if trace.plot_points.is_empty() {
                    continue;
                }

                plot_ui.line(
                    Line::new(trace.label.clone(), trace.plot_points.clone())
                        .allow_hover(false)
                        .width(if trace.is_active { 2.5 } else { 1.5 })
                        .color(trace.color),
                );
            }
        });

    if let Some((rt, point, color)) = selected_rt_marker {
        paint_selected_chromatogram_marker(ui, &plot_response.transform, rt, point, color);
    }
    if show_peak_labels {
        paint_chromatogram_peak_labels(ui, &plot_response, &traces);
    }

    if let Some(pointer) = plot_response.response.hover_pos()
        && let Some((trace, index)) = nearest_visible_trace_point(&traces, &plot_response, pointer)
    {
        let raw_point = trace.raw_points[index];
        let plot_point = trace.plot_points[index];
        paint_data_label(
            ui,
            &plot_response,
            PlotPoint::new(plot_point[0], plot_point[1]),
            format!("RT: {:.3} min\nI: {:.3e}", raw_point[0], raw_point[1]),
            trace.color,
        );
    }

    let interaction = handle_manual_plot_interaction(
        ui,
        &plot_response,
        zoom_state,
        PointerButton::Primary,
        |min_x, max_x| traces_bounds_for_x_range(&traces, min_x, max_x),
    );

    if let Some(pointer_pos) = interaction.clicked_pointer_position
        && !interaction.zoom_applied
        && let Some((trace, point_index)) =
            nearest_visible_trace_point(&traces, &plot_response, pointer_pos)
        && let Some(next_selection) = trace.scan_ordinals.get(point_index).copied()
    {
        *active_run_index = trace.run_index;
        if let Some(active_workspace) = runs.get_mut(*active_run_index) {
            active_workspace.set_selected_scan(next_selection);
        }
    }
}

pub fn spectrum_panel(
    ui: &mut egui::Ui,
    workspace: &mut RunWorkspace,
    run_index: usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: TicTraceKind,
    show_grid: bool,
    show_peak_labels: bool,
    ms2_match_tolerance: Option<mzpeaks::Tolerance>,
    xic_state: &mut XicState,
    qc_state: &mut QcState,
    show_ms2_panel: &mut bool,
) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    let Some(scan) = workspace.run.scan(workspace.selected_scan_ordinal) else {
        ui.label("No scan selected.");
        return;
    };
    let summary = workspace
        .run
        .scan_summary(workspace.selected_scan_ordinal)
        .expect("scan and summary vectors must stay aligned");

    ui.heading("Spectrum");
    ui.label(
        RichText::new(scan_summary(workspace.selected_scan_ordinal, scan, summary)).monospace(),
    );
    ui.label(
        "Drag to zoom. Shift-drag horizontally to define an XIC window. Right-click a peak for MS2/QC actions. Double-click to reset.",
    );

    let spectrum_color = run_color(run_index);
    let full_bounds = spectrum_bounds(scan);
    let zoom_bounds = workspace.spectrum_zoom.bounds.or(full_bounds);
    let plot_height = ui.available_height().max(180.0);
    let plot_response =
        locked_zoom_plot("spectrum_plot", plot_height, show_grid).show(ui, |plot_ui| {
            if let Some(bounds) = zoom_bounds {
                plot_ui.set_auto_bounds(false);
                plot_ui.set_plot_bounds(bounds);
            } else {
                plot_ui.set_auto_bounds(true);
            }
        });

    if let Some(window) = xic_state.window {
        paint_active_mass_window(ui, &plot_response, window);
    }
    paint_spectrum_sticks(ui, &plot_response, scan, spectrum_color);
    if show_peak_labels {
        paint_spectrum_peak_labels(ui, &plot_response, scan, spectrum_color);
    }

    if let Some(pointer) = plot_response
        .response
        .hover_pos()
        .map(|position| plot_response.transform.value_from_position(position))
    {
        let peaks: Vec<(f64, f64)> = scan
            .peaks()
            .iter()
            .map(|peak| (peak.mz, f64::from(peak.intensity)))
            .collect();
        if let Some((mz, intensity)) = nearest_spectrum_peak(&peaks, pointer.x) {
            paint_data_label(
                ui,
                &plot_response,
                PlotPoint::new(mz, intensity),
                format!("m/z: {:.5}\nI: {:.3e}", mz, intensity),
                spectrum_color,
            );
        }
    }

    let peaks: Vec<(f64, f64)> = scan
        .peaks()
        .iter()
        .map(|peak| (peak.mz, f64::from(peak.intensity)))
        .collect();
    let mut pending_ms2_selection = None;
    let mut clear_ms2_selection = false;
    if plot_response.response.secondary_clicked() {
        workspace.spectrum_context_peak = plot_response
            .response
            .interact_pointer_pos()
            .map(|position| plot_response.transform.value_from_position(position))
            .and_then(|pointer| nearest_spectrum_peak(&peaks, pointer.x));
    }
    let mut clear_context_peak = false;
    plot_response.response.context_menu(|ui| {
        let Some((mz, _)) = workspace.spectrum_context_peak else {
            ui.label("No peak under cursor.");
            return;
        };

        if scan.ms_level() == 1 {
            if ui
                .add_enabled(
                    ms2_match_tolerance.is_some(),
                    egui::Button::new("Show closest MS2"),
                )
                .clicked()
            {
                if let Some(tolerance) = ms2_match_tolerance
                    && let Some(ms2_ordinal) = workspace.run.nearest_associated_ms2_for_peak(
                        workspace.selected_scan_ordinal,
                        mz,
                        tolerance,
                    )
                {
                    pending_ms2_selection = Some(ms2_ordinal);
                    *show_ms2_panel = true;
                } else {
                    clear_ms2_selection = true;
                }
                clear_context_peak = true;
                ui.close();
            }
        }

        if ui.button("Add feature to QC table").clicked() {
            if let Err(error) = qc_state.add_feature_from_peak(mz, scan.start_time()) {
                qc_state.error = Some(error);
            }
            clear_context_peak = true;
            ui.close();
        }
    });
    if clear_context_peak || !plot_response.response.context_menu_opened() {
        workspace.spectrum_context_peak = None;
    }

    if let Some(window) =
        handle_horizontal_mass_range_selection(ui, &plot_response, &mut xic_state.drag_state)
    {
        xic_state.activate_window(window);
        *chromatogram_mode = ChromatogramMode::Xic;
    }

    let mass_selection_active =
        xic_state.drag_state.start.is_some() || ui.input(|input| input.modifiers.shift);
    if !mass_selection_active {
        let _ = handle_manual_plot_interaction(
            ui,
            &plot_response,
            &mut workspace.spectrum_zoom,
            PointerButton::Primary,
            |min_x, max_x| spectrum_bounds_for_x_range(scan, min_x, max_x),
        );
    }

    if let Some(ms2_ordinal) = pending_ms2_selection {
        workspace.set_selected_ms2_scan(ms2_ordinal);
    } else if clear_ms2_selection {
        workspace.selected_ms2_scan_ordinal = None;
        workspace.ms2_spectrum_zoom = PlotZoomState::default();
    }

    let _ = tic_trace_kind;
}

pub fn ms2_spectrum_panel(
    ui: &mut egui::Ui,
    workspace: &mut RunWorkspace,
    run_index: usize,
    show_grid: bool,
    show_peak_labels: bool,
) -> bool {
    let mut close_requested = false;
    ui.horizontal(|ui| {
        ui.heading("Fragmentation Spectrum");
        if ui.button("Close").clicked() {
            close_requested = true;
        }
    });

    let Some(ms2_ordinal) = workspace.selected_ms2_scan_ordinal else {
        ui.label("Right-click an MS1 peak in the spectrum panel to open the closest associated MS2 scan.");
        return close_requested;
    };

    let Some(scan) = workspace.run.scan(ms2_ordinal) else {
        ui.label("Selected MS2 scan is unavailable.");
        return close_requested;
    };

    let summary = workspace
        .run
        .scan_summary(ms2_ordinal)
        .expect("scan and summary vectors must stay aligned");
    let precursor_label = scan
        .precursor()
        .map(format_precursor_label)
        .unwrap_or_else(|| "precursor metadata unavailable".to_owned());

    ui.label(RichText::new(scan_summary(ms2_ordinal, scan, summary)).monospace());
    ui.label(precursor_label);
    ui.label("Drag to zoom. Double-click to reset.");

    let spectrum_color = run_color(run_index);
    let full_bounds = spectrum_bounds(scan);
    let zoom_bounds = workspace.ms2_spectrum_zoom.bounds.or(full_bounds);
    let plot_height = ui.available_height().max(180.0);
    let plot_response =
        locked_zoom_plot("ms2_spectrum_plot", plot_height, show_grid).show(ui, |plot_ui| {
            if let Some(bounds) = zoom_bounds {
                plot_ui.set_auto_bounds(false);
                plot_ui.set_plot_bounds(bounds);
            } else {
                plot_ui.set_auto_bounds(true);
            }
        });

    paint_spectrum_sticks(ui, &plot_response, scan, spectrum_color);
    if show_peak_labels {
        paint_spectrum_peak_labels(ui, &plot_response, scan, spectrum_color);
    }

    if let Some(pointer) = plot_response
        .response
        .hover_pos()
        .map(|position| plot_response.transform.value_from_position(position))
    {
        let peaks: Vec<(f64, f64)> = scan
            .peaks()
            .iter()
            .map(|peak| (peak.mz, f64::from(peak.intensity)))
            .collect();
        if let Some((mz, intensity)) = nearest_spectrum_peak(&peaks, pointer.x) {
            paint_data_label(
                ui,
                &plot_response,
                PlotPoint::new(mz, intensity),
                format!("m/z: {:.5}\nI: {:.3e}", mz, intensity),
                spectrum_color,
            );
        }
    }

    let _ = handle_manual_plot_interaction(
        ui,
        &plot_response,
        &mut workspace.ms2_spectrum_zoom,
        PointerButton::Primary,
        |min_x, max_x| spectrum_bounds_for_x_range(scan, min_x, max_x),
    );

    close_requested
}

fn build_run_traces(
    runs: &[RunWorkspace],
    active_run_index: usize,
    chromatogram_mode: ChromatogramMode,
    tic_trace_kind: TicTraceKind,
    run_display_mode: RunDisplayMode,
    xic_window: Option<MzRange>,
) -> Vec<RunTrace> {
    let mut traces = runs
        .iter()
        .enumerate()
        .filter(|(_, workspace)| workspace.visible)
        .map(|(index, workspace)| {
            let color = run_color(index);
            let is_active = index == active_run_index;

            let (raw_points, scan_ordinals, selected_plot_point) = match chromatogram_mode {
                ChromatogramMode::Tic => {
                    let (raw_points, scan_ordinals) = match tic_trace_kind {
                        TicTraceKind::AllScans => (
                            workspace.run.tic_points(tic_trace_kind),
                            (0..workspace.run.scans.len()).collect(),
                        ),
                        TicTraceKind::Ms1Only => (
                            workspace.run.tic_points(tic_trace_kind),
                            workspace.run.ms1_scan_ordinals.clone(),
                        ),
                    };
                    let selected = workspace
                        .run
                        .scan(workspace.selected_scan_ordinal)
                        .and_then(|scan| {
                            let summary = workspace
                                .run
                                .scan_summary(workspace.selected_scan_ordinal)?;
                            workspace
                                .run
                                .includes_scan_in_tic(
                                    tic_trace_kind,
                                    workspace.selected_scan_ordinal,
                                )
                                .then_some([scan.start_time(), f64::from(summary.tic)])
                        });
                    (raw_points, scan_ordinals, selected)
                }
                ChromatogramMode::Xic => {
                    if let Some(window) = xic_window {
                        let trace = workspace
                            .run
                            .extract_base_peak_chromatogram(tic_trace_kind, window);
                        let selected_plot_point =
                            trace.point_for_scan(workspace.selected_scan_ordinal);
                        (trace.points, trace.scan_ordinals, selected_plot_point)
                    } else {
                        (Vec::new(), Vec::new(), None)
                    }
                }
            };

            RunTrace {
                run_index: index,
                label: workspace.run.display_name.clone(),
                color,
                scan_ordinals,
                raw_points,
                plot_points: Vec::new(),
                selected_plot_point,
                baseline_y: 0.0,
                is_active,
            }
        })
        .collect::<Vec<_>>();

    let mut offset = 0.0_f64;
    for trace in &mut traces {
        if run_display_mode == RunDisplayMode::Stacked {
            trace.baseline_y = offset;
        }

        trace.plot_points = trace
            .raw_points
            .iter()
            .map(|point| [point[0], point[1] + trace.baseline_y])
            .collect();
        trace.selected_plot_point = trace
            .selected_plot_point
            .map(|point| [point[0], point[1] + trace.baseline_y]);

        if run_display_mode == RunDisplayMode::Stacked {
            let max_y = trace
                .raw_points
                .iter()
                .fold(0.0_f64, |acc, point| acc.max(point[1]));
            let gap = max_y.max(1.0) * 0.15;
            offset += max_y + gap;
        }
    }

    traces
}

fn scan_summary(
    ordinal: usize,
    scan: &mzdata::spectrum::Spectrum,
    summary: &mzdata::spectrum::SpectrumSummary,
) -> String {
    format!(
        "scan {} | native index {} | id {} | MS{} | RT {:.3} min | peaks {} | TIC {:.3e} | base peak {:.4} @ {:.3e}",
        ordinal,
        scan.index(),
        scan.id(),
        scan.ms_level(),
        scan.start_time(),
        summary.count,
        summary.tic,
        summary.base_peak.mz,
        summary.base_peak.intensity,
    )
}

fn feature_boxplot(
    ui: &mut egui::Ui,
    measurements: &[(usize, String, FeatureMeasurement)],
    show_grid: bool,
) {
    let max_height = measurements
        .iter()
        .fold(0.0_f64, |acc, (_, _, measurement)| {
            acc.max(measurement.peak_height)
        })
        .max(1.0);
    let boxes = measurements
        .iter()
        .enumerate()
        .filter_map(|(position, (run_index, label, measurement))| {
            feature_box_spread(&measurement.trace_points, max_height).map(|spread| {
                BoxElem::new(position as f64 + 1.0, spread)
                    .name(label)
                    .fill(run_color(*run_index).linear_multiply(0.20))
                    .stroke(Stroke::new(1.5, run_color(*run_index)))
                    .box_width(0.55)
                    .whisker_width(0.30)
            })
        })
        .collect::<Vec<_>>();

    if boxes.is_empty() {
        ui.label("No feature signal was detected in the selected RT window.");
        return;
    }

    let plot_height = ui.available_height().max(160.0);
    Plot::new("feature_boxplot")
        .height(plot_height)
        .show_grid(show_grid)
        .show_x(false)
        .show_y(false)
        .allow_drag(false)
        .allow_scroll(false)
        .allow_zoom(false)
        .allow_axis_zoom_drag(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .show(ui, |plot_ui| {
            plot_ui.box_plot(BoxPlot::new("Feature intensity", boxes).vertical());
        });

    ui.horizontal_wrapped(|ui| {
        for (position, (run_index, label, _)) in measurements.iter().enumerate() {
            ui.colored_label(
                run_color(*run_index),
                format!("{}: {}", position + 1, label),
            );
        }
    });
}

fn qc_sst_panel(
    ui: &mut egui::Ui,
    runs: &[RunWorkspace],
    active_run_index: usize,
    qc_state: &mut QcState,
    show_grid: bool,
) {
    ui.heading("QC / SST");
    ui.label("Build a feature table and compare relative peak heights across the selected runs.");

    ui.horizontal_wrapped(|ui| {
        ui.label("Label");
        ui.add(egui::TextEdit::singleline(&mut qc_state.label_input).desired_width(110.0));
        ui.label("m/z");
        ui.add(egui::TextEdit::singleline(&mut qc_state.center_mz_input).desired_width(90.0));
        ui.label("ppm");
        ui.add(egui::TextEdit::singleline(&mut qc_state.ppm_input).desired_width(56.0));
        ui.label("RT");
        ui.add(egui::TextEdit::singleline(&mut qc_state.rt_input).desired_width(72.0));
        ui.label("RT tol");
        ui.add(egui::TextEdit::singleline(&mut qc_state.rt_tolerance_input).desired_width(64.0));
        ui.label("Scans:");
        ui.selectable_value(
            &mut qc_state.scan_kind,
            TicTraceKind::AllScans,
            TicTraceKind::AllScans.label(),
        );
        ui.selectable_value(
            &mut qc_state.scan_kind,
            TicTraceKind::Ms1Only,
            TicTraceKind::Ms1Only.label(),
        );
        if ui.button("Use selected RT").clicked()
            && let Some(workspace) = runs.get(active_run_index)
            && let Some(scan) = workspace.run.scan(workspace.selected_scan_ordinal)
        {
            qc_state.rt_input = format!("{:.4}", scan.start_time());
        }
        if ui.button("Add feature").clicked() {
            if let Err(error) = qc_state.add_feature_from_inputs() {
                qc_state.error = Some(error);
            }
        }
        if ui.button("Clear list").clicked() {
            qc_state.clear_features();
        }
    });

    if let Some(error) = &qc_state.error {
        ui.colored_label(Color32::from_rgb(180, 64, 32), error);
    }

    let selected_runs = runs
        .iter()
        .enumerate()
        .filter(|(_, workspace)| workspace.include_in_qc)
        .collect::<Vec<_>>();

    ui.label(format!(
        "QC runs selected: {} / {}",
        selected_runs.len(),
        runs.len()
    ));
    ui.horizontal_wrapped(|ui| {
        ui.label("Plot scale:");
        ui.selectable_value(
            &mut qc_state.plot_scale,
            QcPlotScale::Raw,
            QcPlotScale::Raw.label(),
        );
        ui.selectable_value(
            &mut qc_state.plot_scale,
            QcPlotScale::RelativePercentMax,
            QcPlotScale::RelativePercentMax.label(),
        );
        ui.separator();
        ui.label("Run labels:");
        ui.selectable_value(
            &mut qc_state.run_label_mode,
            QcRunLabelMode::SampleName,
            QcRunLabelMode::SampleName.label(),
        );
        ui.selectable_value(
            &mut qc_state.run_label_mode,
            QcRunLabelMode::Timestamp,
            QcRunLabelMode::Timestamp.label(),
        );
        ui.separator();
        if ui.button("Show all").clicked() {
            for feature in &mut qc_state.features {
                feature.enabled = true;
            }
        }
        if ui.button("Hide all").clicked() {
            for feature in &mut qc_state.features {
                feature.enabled = false;
            }
        }
    });

    if qc_state.features.is_empty() {
        ui.label("Add one or more QC features.");
        return;
    }

    let mut remove_feature = None;
    egui::CollapsingHeader::new("Feature Table")
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("qc_feature_table")
                .striped(true)
                .show(ui, |ui| {
                    ui.strong("Show");
                    ui.strong("Feature");
                    ui.strong("m/z window");
                    ui.strong("RT");
                    ui.strong("RT tol");
                    ui.end_row();

                    for (index, feature) in qc_state.features.iter_mut().enumerate() {
                        ui.checkbox(&mut feature.enabled, "");
                        ui.colored_label(feature_color(index), &feature.label);
                        ui.label(feature.query.mz_range.label());
                        ui.label(format!("{:.3}", feature.query.target_rt_minutes));
                        ui.label(format!("{:.3}", feature.query.rt_tolerance_minutes));
                        if ui.small_button("Remove").clicked() {
                            remove_feature = Some(index);
                        }
                        ui.end_row();
                    }
                });
        });

    if let Some(index) = remove_feature {
        qc_state.features.remove(index);
    }

    if selected_runs.is_empty() {
        ui.label("Select one or more runs with the `QC` checkbox in the left sidebar.");
        return;
    }

    let summary = qc_summary(selected_runs.as_slice(), qc_state);

    ui.add_space(8.0);
    egui::CollapsingHeader::new("Run Summary Table")
        .default_open(false)
        .show(ui, |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                egui::Grid::new("qc_relative_grid")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong("Run");
                        for feature in &qc_state.features {
                            ui.strong(&feature.label);
                        }
                        ui.end_row();

                        for (run_index, workspace) in
                            runs.iter().enumerate().filter(|(_, w)| w.include_in_qc)
                        {
                            ui.colored_label(
                                run_color(run_index),
                                qc_run_label(workspace, qc_state.run_label_mode),
                            );
                            if let Some(values) =
                                summary.iter().find(|(index, _)| *index == run_index)
                            {
                                let normalized = normalized_qc_values(&summary, values.1.len());
                                for (feature_index, value) in values.1.iter().enumerate() {
                                    let display = match qc_state.plot_scale {
                                        QcPlotScale::Raw => *value,
                                        QcPlotScale::RelativePercentMax => normalized
                                            .iter()
                                            .find(|(index, _)| *index == run_index)
                                            .map(|(_, per_feature)| per_feature[feature_index])
                                            .unwrap_or_default(),
                                    };
                                    ui.label(match qc_state.plot_scale {
                                        QcPlotScale::Raw => format!("{:.2e}", display),
                                        QcPlotScale::RelativePercentMax => {
                                            format!("{:.1}", display)
                                        }
                                    });
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        });

    ui.add_space(8.0);
    ui.label("Closest-feature peak height trend across runs.");
    qc_summary_plot(
        ui,
        runs,
        &summary,
        &qc_state.features,
        qc_state.plot_scale,
        qc_state.run_label_mode,
        show_grid,
    );
}

fn qc_summary(
    selected_runs: &[(usize, &RunWorkspace)],
    qc_state: &QcState,
) -> Vec<(usize, Vec<f64>)> {
    selected_runs
        .iter()
        .map(|(run_index, workspace)| {
            let values = qc_state
                .features
                .iter()
                .map(|feature| {
                    workspace
                        .run
                        .quantify_feature(qc_state.scan_kind, feature.query)
                        .matched_peak_height
                })
                .collect::<Vec<_>>();
            (*run_index, values)
        })
        .collect::<Vec<_>>()
}

fn qc_summary_plot(
    ui: &mut egui::Ui,
    runs: &[RunWorkspace],
    summary: &[(usize, Vec<f64>)],
    features: &[crate::gui::QcFeature],
    plot_scale: QcPlotScale,
    run_label_mode: QcRunLabelMode,
    show_grid: bool,
) {
    if summary.is_empty() || features.is_empty() {
        return;
    }

    let visible_features = features
        .iter()
        .enumerate()
        .filter(|(_, feature)| feature.enabled)
        .collect::<Vec<_>>();
    if visible_features.is_empty() {
        ui.label("Enable at least one feature to plot.");
        return;
    }

    let normalized = normalized_qc_values(summary, features.len());
    let x_axis_labels = summary
        .iter()
        .enumerate()
        .map(|(position, (run_index, _))| {
            let label = runs
                .get(*run_index)
                .map(|workspace| qc_run_axis_label(workspace, run_label_mode))
                .unwrap_or_else(|| format!("R{}", position + 1));
            (position as i64 + 1, label)
        })
        .collect::<Vec<_>>();
    let plot_height = ui.available_height().max(180.0);

    Plot::new("qc_summary_plot")
        .height(plot_height)
        .show_grid(show_grid)
        .show_x(true)
        .show_y(true)
        .x_axis_label("Run")
        .x_axis_formatter(move |mark, _range| {
            let key = mark.value.round() as i64;
            if (mark.value - key as f64).abs() <= 0.25 {
                x_axis_labels
                    .iter()
                    .find(|(index, _)| *index == key)
                    .map(|(_, label)| label.clone())
                    .unwrap_or_default()
            } else {
                String::new()
            }
        })
        .allow_drag(false)
        .allow_scroll(false)
        .allow_zoom(false)
        .allow_axis_zoom_drag(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
        .show(ui, |plot_ui| {
            for (feature_index, feature) in &visible_features {
                let series = summary
                    .iter()
                    .enumerate()
                    .map(|(position, (_, values))| {
                        let y = match plot_scale {
                            QcPlotScale::Raw => values[*feature_index],
                            QcPlotScale::RelativePercentMax => {
                                normalized[position].1[*feature_index]
                            }
                        };
                        [position as f64 + 1.0, y]
                    })
                    .collect::<Vec<_>>();
                let color = feature_color(*feature_index);
                plot_ui.line(
                    Line::new(feature.label.clone(), series.clone())
                        .color(color)
                        .width(2.0),
                );
                plot_ui.points(Points::new(String::new(), series).color(color).radius(4.0));
            }
        });

    ui.horizontal_wrapped(|ui| {
        ui.label("Visible features:");
        for (index, feature) in visible_features {
            ui.colored_label(feature_color(index), &feature.label);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Runs:");
        for (position, (run_index, _)) in summary.iter().enumerate() {
            let name = runs
                .get(*run_index)
                .map(|workspace| qc_run_label(workspace, run_label_mode))
                .unwrap_or_else(|| "unknown".to_owned());
            ui.colored_label(
                run_color(*run_index),
                format!("R{}: {}", position + 1, name),
            );
        }
    });
}

fn normalized_qc_values(
    summary: &[(usize, Vec<f64>)],
    feature_count: usize,
) -> Vec<(usize, Vec<f64>)> {
    let mut normalized = summary.to_vec();
    for feature_index in 0..feature_count {
        let max_value = normalized
            .iter()
            .fold(0.0_f64, |acc, (_, values)| acc.max(values[feature_index]));
        for (_, values) in &mut normalized {
            values[feature_index] = if max_value > 0.0 {
                values[feature_index] / max_value * 100.0
            } else {
                0.0
            };
        }
    }
    normalized
}

fn feature_box_spread(points: &[[f64; 2]], normalization_height: f64) -> Option<BoxSpread> {
    if points.is_empty() || normalization_height <= 0.0 {
        return None;
    }

    let mut values = points
        .iter()
        .map(|point| point[1] / normalization_height * 100.0)
        .filter(|value| value.is_finite())
        .collect::<Vec<_>>();
    if values.is_empty() {
        return None;
    }
    values.sort_by(|a, b| a.total_cmp(b));

    Some(BoxSpread::new(
        *values.first()?,
        percentile(&values, 0.25),
        percentile(&values, 0.50),
        percentile(&values, 0.75),
        *values.last()?,
    ))
}

fn percentile(sorted_values: &[f64], fraction: f64) -> f64 {
    let last_index = sorted_values.len().saturating_sub(1);
    let position = (last_index as f64) * fraction.clamp(0.0, 1.0);
    let lower_index = position.floor() as usize;
    let upper_index = position.ceil() as usize;
    let lower = sorted_values[lower_index];
    let upper = sorted_values[upper_index];
    if lower_index == upper_index {
        lower
    } else {
        let t = position - lower_index as f64;
        lower + (upper - lower) * t
    }
}

fn relative_percent(value: f64, max_value: f64) -> String {
    if max_value > 0.0 {
        format!("{:.1}", value / max_value * 100.0)
    } else {
        "0.0".to_owned()
    }
}

fn format_precursor_label(precursor: &mzdata::spectrum::Precursor) -> String {
    let selected_ion = precursor
        .ions
        .first()
        .map(|ion| format!("selected ion {:.5} m/z", ion.mz))
        .unwrap_or_else(|| "selected ion unavailable".to_owned());
    let isolation = if precursor.isolation_window.is_empty() {
        "isolation window unavailable".to_owned()
    } else {
        format!(
            "window {:.5}-{:.5}",
            precursor.isolation_window.lower_bound, precursor.isolation_window.upper_bound
        )
    };
    format!("{} | {}", selected_ion, isolation)
}

fn locked_zoom_plot<'a>(id: &'a str, height: f32, show_grid: bool) -> Plot<'a> {
    Plot::new(id)
        .height(height)
        .show_grid(show_grid)
        .show_x(false)
        .show_y(false)
        .allow_drag(false)
        .allow_scroll(false)
        .allow_zoom(false)
        .allow_axis_zoom_drag(false)
        .allow_boxed_zoom(false)
        .allow_double_click_reset(false)
}

fn paint_spectrum_sticks(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<()>,
    scan: &mzdata::spectrum::Spectrum,
    color: Color32,
) {
    let transform = &plot_response.transform;
    let bounds = transform.bounds();
    let min_mz = bounds.min()[0];
    let max_mz = bounds.max()[0];
    let max_intensity = bounds.max()[1];
    let painter = ui.painter().with_clip_rect(*transform.frame());
    let stroke = Stroke::new(1.8, color);

    for peak in scan.peaks().iter() {
        let intensity = f64::from(peak.intensity);
        if peak.mz < min_mz || peak.mz > max_mz || intensity <= 0.0 {
            continue;
        }

        let base = transform.position_from_point(&PlotPoint::new(peak.mz, 0.0));
        let tip =
            transform.position_from_point(&PlotPoint::new(peak.mz, intensity.min(max_intensity)));
        painter.line_segment([base, tip], stroke);
    }
}

fn paint_data_label<R>(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<R>,
    point: PlotPoint,
    text: String,
    color: Color32,
) {
    let frame = *plot_response.transform.frame();
    let painter = ui.painter().with_clip_rect(frame);
    let font_id = TextStyle::Monospace.resolve(ui.style());
    let text_color = ui.visuals().text_color();
    let screen_pos = plot_response.transform.position_from_point(&point);
    let x_offset = if screen_pos.x > frame.center().x {
        -8.0
    } else {
        8.0
    };
    let y_offset = if screen_pos.y < frame.center().y {
        8.0
    } else {
        -8.0
    };
    let anchor = match (
        screen_pos.x > frame.center().x,
        screen_pos.y < frame.center().y,
    ) {
        (true, true) => Align2::RIGHT_TOP,
        (true, false) => Align2::RIGHT_BOTTOM,
        (false, true) => Align2::LEFT_TOP,
        (false, false) => Align2::LEFT_BOTTOM,
    };

    let galley = painter.layout_no_wrap(text, font_id, text_color);
    let rect = anchor.anchor_size(
        egui::pos2(screen_pos.x + x_offset, screen_pos.y + y_offset),
        galley.size(),
    );

    painter.circle_filled(screen_pos, 3.5, color);
    painter.rect_filled(
        rect.expand(4.0),
        ui.style().visuals.window_corner_radius,
        ui.style().visuals.extreme_bg_color.gamma_multiply(0.75),
    );
    painter.galley(rect.min, galley, text_color);
}

fn paint_annotation_label<R>(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<R>,
    point: PlotPoint,
    text: String,
    color: Color32,
    occupied_rects: &mut Vec<egui::Rect>,
    avoid_points: &[egui::Pos2],
) {
    let frame = *plot_response.transform.frame();
    let painter = ui.painter().with_clip_rect(frame);
    let font_id = TextStyle::Small.resolve(ui.style());
    let text_color = color;
    let screen_pos = plot_response.transform.position_from_point(&point);
    let galley = painter.layout_no_wrap(text, font_id, text_color);
    let text_padding = egui::vec2(4.0, 2.0);
    let Some(rect) = annotation_rect(
        frame,
        screen_pos,
        galley.size(),
        text_padding,
        occupied_rects,
        avoid_points,
    ) else {
        return;
    };

    painter.galley(rect.min + text_padding, galley, text_color);
    occupied_rects.push(rect.expand(4.0));
}

fn paint_selected_chromatogram_marker(
    ui: &mut egui::Ui,
    transform: &egui_plot::PlotTransform,
    rt: f64,
    selected_point: PlotPoint,
    color: Color32,
) {
    let frame = *transform.frame();
    let painter = ui.painter().with_clip_rect(frame);
    let top = egui::pos2(
        transform
            .position_from_point(&PlotPoint::new(rt, transform.bounds().max()[1]))
            .x,
        frame.top(),
    );
    let bottom = egui::pos2(top.x, frame.bottom());
    painter.line_segment([top, bottom], Stroke::new(2.0, color));
    painter.circle_filled(transform.position_from_point(&selected_point), 4.5, color);
}

fn paint_chromatogram_peak_labels(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<()>,
    traces: &[RunTrace],
) {
    let avoid_points = traces
        .iter()
        .flat_map(|trace| trace.plot_points.iter())
        .map(|point| {
            plot_response
                .transform
                .position_from_point(&PlotPoint::new(point[0], point[1]))
        })
        .collect::<Vec<_>>();
    let mut occupied_rects = Vec::new();

    for trace in traces {
        for index in chromatogram_label_indices(trace, &plot_response.transform.bounds()) {
            let plot_point = trace.plot_points[index];
            let raw_point = trace.raw_points[index];
            paint_annotation_label(
                ui,
                plot_response,
                PlotPoint::new(plot_point[0], plot_point[1]),
                format!("{:.2}", raw_point[0]),
                trace.color,
                &mut occupied_rects,
                &avoid_points,
            );
        }
    }
}

fn chromatogram_label_indices(trace: &RunTrace, bounds: &PlotBounds) -> Vec<usize> {
    if trace.raw_points.is_empty() {
        return Vec::new();
    }

    let min_x = bounds.min()[0];
    let max_x = bounds.max()[0];
    let min_y = bounds.min()[1];
    let max_y = bounds.max()[1];

    let mut candidates = trace
        .raw_points
        .iter()
        .zip(trace.plot_points.iter())
        .enumerate()
        .filter(|(_, (raw_point, plot_point))| {
            raw_point[0] >= min_x
                && raw_point[0] <= max_x
                && plot_point[1] >= min_y
                && plot_point[1] <= max_y
        })
        .filter_map(|(index, (_, plot_point))| {
            let current = plot_point[1];
            let left = index
                .checked_sub(1)
                .and_then(|prev| trace.plot_points.get(prev))
                .map(|point| point[1]);
            let right = trace.plot_points.get(index + 1).map(|point| point[1]);
            let is_local_max = left.map_or(true, |value| current >= value)
                && right.map_or(true, |value| current >= value);
            is_local_max.then_some((index, current))
        })
        .collect::<Vec<_>>();

    if candidates.is_empty() {
        if let Some((index, _)) = trace
            .plot_points
            .iter()
            .enumerate()
            .filter(|(_, point)| {
                point[0] >= min_x && point[0] <= max_x && point[1] >= min_y && point[1] <= max_y
            })
            .max_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]))
        {
            return vec![index];
        }
        return Vec::new();
    }

    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    candidates.truncate(CHROMATOGRAM_LABEL_COUNT);
    candidates.sort_by_key(|(index, _)| *index);
    candidates.into_iter().map(|(index, _)| index).collect()
}

fn paint_spectrum_peak_labels(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<()>,
    scan: &mzdata::spectrum::Spectrum,
    color: Color32,
) {
    let bounds = plot_response.transform.bounds();
    let min_mz = bounds.min()[0];
    let max_mz = bounds.max()[0];
    let max_intensity = bounds.max()[1];

    let mut candidates = scan
        .peaks()
        .iter()
        .filter(|peak| peak.mz >= min_mz && peak.mz <= max_mz)
        .map(|peak| (peak.mz, f64::from(peak.intensity)))
        .collect::<Vec<_>>();
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let avoid_points = candidates
        .iter()
        .map(|(mz, intensity)| {
            plot_response
                .transform
                .position_from_point(&PlotPoint::new(*mz, (*intensity).min(max_intensity)))
        })
        .collect::<Vec<_>>();
    let mut occupied_rects = Vec::new();

    for (mz, intensity) in candidates.into_iter().take(SPECTRUM_LABEL_COUNT) {
        paint_annotation_label(
            ui,
            plot_response,
            PlotPoint::new(mz, intensity.min(max_intensity)),
            format!("{:.4}", mz),
            color,
            &mut occupied_rects,
            &avoid_points,
        );
    }
}

fn annotation_rect(
    frame: egui::Rect,
    screen_pos: egui::Pos2,
    text_size: egui::Vec2,
    text_padding: egui::Vec2,
    occupied_rects: &[egui::Rect],
    avoid_points: &[egui::Pos2],
) -> Option<egui::Rect> {
    let label_size = text_size + text_padding * 2.0;
    let gap_x = 3.0;
    let gap_y = 2.0;
    let candidates = [
        egui::pos2(screen_pos.x + gap_x, screen_pos.y - label_size.y * 0.5),
        egui::pos2(screen_pos.x + gap_x, screen_pos.y - label_size.y - gap_y),
        egui::pos2(screen_pos.x + gap_x, screen_pos.y + gap_y),
        egui::pos2(
            screen_pos.x - gap_x - label_size.x,
            screen_pos.y - label_size.y * 0.5,
        ),
        egui::pos2(
            screen_pos.x - gap_x - label_size.x,
            screen_pos.y - label_size.y - gap_y,
        ),
        egui::pos2(screen_pos.x - gap_x - label_size.x, screen_pos.y + gap_y),
    ];

    for min in candidates {
        let rect = egui::Rect::from_min_size(min, label_size);
        if !frame.contains_rect(rect) {
            continue;
        }
        if occupied_rects
            .iter()
            .any(|occupied| occupied.intersects(rect))
        {
            continue;
        }
        let expanded = rect.expand2(egui::vec2(2.0, 2.0));
        let collides_with_data = avoid_points
            .iter()
            .any(|point| *point != screen_pos && expanded.contains(*point));
        if collides_with_data {
            continue;
        }
        return Some(rect);
    }

    let fallback_min = egui::pos2(
        (screen_pos.x + gap_x).clamp(frame.left(), frame.right() - label_size.x),
        (screen_pos.y - label_size.y * 0.5).clamp(frame.top(), frame.bottom() - label_size.y),
    );
    let rect = egui::Rect::from_min_size(fallback_min, label_size);
    frame.contains_rect(rect).then_some(rect)
}

fn paint_active_mass_window(ui: &mut egui::Ui, plot_response: &PlotResponse<()>, window: MzRange) {
    let frame = *plot_response.transform.frame();
    let left = plot_response
        .transform
        .position_from_point(&PlotPoint::new(
            window.min_mz,
            plot_response.transform.bounds().min()[1],
        ))
        .x;
    let right = plot_response
        .transform
        .position_from_point(&PlotPoint::new(
            window.max_mz,
            plot_response.transform.bounds().min()[1],
        ))
        .x;
    let selection_rect = egui::Rect::from_x_y_ranges(
        left.min(right)..=left.max(right),
        frame.top()..=frame.bottom(),
    )
    .intersect(frame);

    if selection_rect.is_positive() {
        let painter = ui.painter().with_clip_rect(frame);
        painter.rect_filled(
            selection_rect,
            0.0,
            Color32::from_rgba_unmultiplied(214, 137, 16, 20),
        );
        painter.rect_stroke(
            selection_rect,
            0.0,
            Stroke::new(1.0, Color32::from_rgb(214, 137, 16)),
            egui::StrokeKind::Outside,
        );
    }
}

#[derive(Default)]
struct PlotInteraction {
    zoom_applied: bool,
    clicked_data_point: Option<PlotPoint>,
    clicked_pointer_position: Option<egui::Pos2>,
}

fn handle_manual_plot_interaction<R>(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<R>,
    zoom_state: &mut PlotZoomState,
    drag_button: PointerButton,
    fit_bounds_for_x_range: impl Fn(f64, f64) -> Option<PlotBounds>,
) -> PlotInteraction {
    let frame = *plot_response.transform.frame();
    let clamp_to_plot = |pointer: egui::Pos2| -> egui::Pos2 {
        egui::pos2(
            pointer.x.clamp(frame.left(), frame.right()),
            pointer.y.clamp(frame.top(), frame.bottom()),
        )
    };
    let mut interaction = PlotInteraction::default();

    if plot_response.response.drag_started_by(drag_button) {
        if let Some(pointer) = plot_response
            .response
            .interact_pointer_pos()
            .filter(|pointer| frame.contains(*pointer))
            .map(clamp_to_plot)
        {
            zoom_state.drag_start = Some(pointer);
            zoom_state.drag_current = Some(pointer);
        }
    }

    if plot_response.response.dragged_by(drag_button) {
        if let Some(pointer) = ui
            .input(|input| input.pointer.latest_pos())
            .map(clamp_to_plot)
            && zoom_state.drag_start.is_some()
        {
            zoom_state.drag_current = Some(pointer);
        }
    }

    if plot_response.response.drag_stopped_by(drag_button) {
        if let (Some(start), Some(current)) =
            (zoom_state.drag_start.take(), zoom_state.drag_current.take())
        {
            if start.distance(current) >= 6.0 {
                if let Some((_, bounds)) =
                    fitted_selection(plot_response, start, current, &fit_bounds_for_x_range)
                {
                    zoom_state.bounds = Some(bounds);
                    interaction.zoom_applied = true;
                    ui.ctx().request_repaint();
                }
            } else {
                interaction.clicked_data_point =
                    Some(plot_response.transform.value_from_position(current));
                interaction.clicked_pointer_position = Some(current);
            }
        }
    }

    if plot_response.response.dragged_by(drag_button) {
        if let (Some(start), Some(current)) = (zoom_state.drag_start, zoom_state.drag_current) {
            if let Some((selection_rect, _)) =
                fitted_selection(plot_response, start, current, &fit_bounds_for_x_range)
            {
                let painter = ui.painter();
                painter.rect_filled(
                    selection_rect,
                    0.0,
                    Color32::from_rgba_unmultiplied(50, 120, 220, 30),
                );
                painter.rect_stroke(
                    selection_rect,
                    0.0,
                    Stroke::new(1.0, Color32::from_rgb(50, 120, 220)),
                    egui::StrokeKind::Outside,
                );
            }
        }
    }

    if interaction.clicked_data_point.is_none() && plot_response.response.clicked_by(drag_button) {
        interaction.clicked_data_point = plot_response
            .response
            .interact_pointer_pos()
            .filter(|pointer| frame.contains(*pointer))
            .map(|pointer| plot_response.transform.value_from_position(pointer));
        interaction.clicked_pointer_position = plot_response
            .response
            .interact_pointer_pos()
            .filter(|pointer| frame.contains(*pointer));
    }

    if plot_response.response.double_clicked() {
        zoom_state.bounds = None;
        zoom_state.drag_start = None;
        zoom_state.drag_current = None;
        interaction.clicked_data_point = None;
        interaction.clicked_pointer_position = None;
        ui.ctx().request_repaint();
    }

    interaction
}

fn handle_horizontal_mass_range_selection<R>(
    ui: &mut egui::Ui,
    plot_response: &PlotResponse<R>,
    drag_state: &mut HorizontalDragState,
) -> Option<MzRange> {
    let frame = *plot_response.transform.frame();
    let clamp_to_plot = |pointer: egui::Pos2| -> egui::Pos2 {
        egui::pos2(
            pointer.x.clamp(frame.left(), frame.right()),
            frame.center().y,
        )
    };

    if ui.input(|input| input.modifiers.shift)
        && plot_response
            .response
            .drag_started_by(PointerButton::Primary)
    {
        if let Some(pointer) = plot_response
            .response
            .interact_pointer_pos()
            .filter(|pointer| frame.contains(*pointer))
            .map(clamp_to_plot)
        {
            drag_state.start = Some(pointer);
            drag_state.current = Some(pointer);
        }
    }

    if drag_state.start.is_some() && plot_response.response.dragged_by(PointerButton::Primary) {
        if let Some(pointer) = ui
            .input(|input| input.pointer.latest_pos())
            .map(clamp_to_plot)
        {
            drag_state.current = Some(pointer);
        }
    }

    let mut selected_window = None;
    if plot_response
        .response
        .drag_stopped_by(PointerButton::Primary)
    {
        if let (Some(start), Some(current)) = (drag_state.start.take(), drag_state.current.take()) {
            if (current.x - start.x).abs() >= 6.0 {
                let min_x = plot_response.transform.value_from_position(start).x;
                let max_x = plot_response.transform.value_from_position(current).x;
                selected_window = MzRange::new(min_x, max_x);
            }
        }
    }

    if let (Some(start), Some(current)) = (drag_state.start, drag_state.current) {
        let selection_rect = egui::Rect::from_x_y_ranges(
            start.x.min(current.x)..=start.x.max(current.x),
            frame.top()..=frame.bottom(),
        )
        .intersect(frame);
        if selection_rect.is_positive() {
            let painter = ui.painter().with_clip_rect(frame);
            painter.rect_filled(
                selection_rect,
                0.0,
                Color32::from_rgba_unmultiplied(214, 137, 16, 26),
            );
            painter.rect_stroke(
                selection_rect,
                0.0,
                Stroke::new(1.0, Color32::from_rgb(214, 137, 16)),
                egui::StrokeKind::Outside,
            );
        }
    }

    selected_window
}

fn points_bounds(points: &[[f64; 2]], include_zero_y: bool) -> Option<PlotBounds> {
    let first = points.first()?;
    let mut min_x = first[0];
    let mut max_x = first[0];
    let mut min_y = if include_zero_y { 0.0 } else { first[1] };
    let mut max_y = first[1];

    for point in points.iter().skip(1) {
        min_x = min_x.min(point[0]);
        max_x = max_x.max(point[0]);
        min_y = min_y.min(point[1]);
        max_y = max_y.max(point[1]);
    }

    let x_padding = axis_padding(min_x, max_x, 0.01, 0.05);
    let y_padding = axis_padding(min_y, max_y, 0.05, 1.0);

    Some(PlotBounds::from_min_max(
        [min_x - x_padding, (min_y - y_padding).max(0.0)],
        [max_x + x_padding, max_y + y_padding],
    ))
}

fn spectrum_bounds(scan: &mzdata::spectrum::Spectrum) -> Option<PlotBounds> {
    let peaks = scan.peaks();
    let min_mz = peaks.get(0)?.mz;
    let max_mz = peaks
        .get(peaks.len().saturating_sub(1))
        .map(|peak| peak.mz)
        .unwrap_or(min_mz);
    let max_intensity = peaks
        .iter()
        .fold(0.0_f64, |acc, peak| acc.max(f64::from(peak.intensity)));
    let mz_padding = axis_padding(min_mz, max_mz, 0.01, 0.05);
    let intensity_padding = axis_padding(0.0, max_intensity, 0.05, 1.0);

    Some(PlotBounds::from_min_max(
        [min_mz - mz_padding, 0.0],
        [max_mz + mz_padding, max_intensity + intensity_padding],
    ))
}

fn fitted_selection<R>(
    plot_response: &PlotResponse<R>,
    start: egui::Pos2,
    current: egui::Pos2,
    fit_bounds_for_x_range: &impl Fn(f64, f64) -> Option<PlotBounds>,
) -> Option<(egui::Rect, PlotBounds)> {
    let frame = *plot_response.transform.frame();
    let left = start.x.min(current.x).clamp(frame.left(), frame.right());
    let right = start.x.max(current.x).clamp(frame.left(), frame.right());
    if right - left < 1.0 {
        return None;
    }

    let min_x = plot_response
        .transform
        .value_from_position(egui::pos2(left, frame.center().y))
        .x;
    let max_x = plot_response
        .transform
        .value_from_position(egui::pos2(right, frame.center().y))
        .x;
    let bounds = fit_bounds_for_x_range(min_x.min(max_x), min_x.max(max_x))?;
    if !bounds.is_valid() {
        return None;
    }

    let top_left = plot_response
        .transform
        .position_from_point(&PlotPoint::new(bounds.min()[0], bounds.max()[1]));
    let bottom_right = plot_response
        .transform
        .position_from_point(&PlotPoint::new(bounds.max()[0], bounds.min()[1]));

    Some((
        egui::Rect::from_two_pos(top_left, bottom_right).intersect(frame),
        bounds,
    ))
}

fn trace_bounds_for_x_range(
    points: &[[f64; 2]],
    min_x: f64,
    max_x: f64,
    baseline_y: f64,
) -> Option<PlotBounds> {
    let (trace_min_x, trace_max_x, trace_max_y) = trace_extents(points)?;
    let min_x = min_x.max(trace_min_x);
    let max_x = max_x.min(trace_max_x);
    if max_x <= min_x {
        return None;
    }

    let mut max_y = baseline_y;
    let mut found = false;

    for window in points.windows(2) {
        let [left, right] = window else {
            continue;
        };
        if left[0] >= min_x && left[0] <= max_x {
            max_y = max_y.max(left[1]);
            found = true;
        }
        if let Some(y) = interpolate_y_at_x(left, right, min_x) {
            max_y = max_y.max(y);
            found = true;
        }
        if let Some(y) = interpolate_y_at_x(left, right, max_x) {
            max_y = max_y.max(y);
            found = true;
        }
    }

    if let Some(last) = points.last()
        && last[0] >= min_x
        && last[0] <= max_x
    {
        max_y = max_y.max(last[1]);
        found = true;
    }

    if !found {
        max_y = trace_max_y;
    }

    let x_padding = axis_padding(min_x, max_x, 0.01, 0.01);
    let y_padding = axis_padding(baseline_y, max_y, 0.08, 1.0);

    Some(PlotBounds::from_min_max(
        [min_x - x_padding, baseline_y],
        [max_x + x_padding, max_y + y_padding],
    ))
}

fn traces_bounds_for_x_range(traces: &[RunTrace], min_x: f64, max_x: f64) -> Option<PlotBounds> {
    let mut combined_bounds: Option<PlotBounds> = None;

    for trace in traces {
        let Some(bounds) =
            trace_bounds_for_x_range(&trace.plot_points, min_x, max_x, trace.baseline_y)
        else {
            continue;
        };

        combined_bounds = Some(match combined_bounds {
            Some(current) => PlotBounds::from_min_max(
                [
                    current.min()[0].min(bounds.min()[0]),
                    current.min()[1].min(bounds.min()[1]),
                ],
                [
                    current.max()[0].max(bounds.max()[0]),
                    current.max()[1].max(bounds.max()[1]),
                ],
            ),
            None => bounds,
        });
    }

    combined_bounds
}

fn spectrum_bounds_for_x_range(
    scan: &mzdata::spectrum::Spectrum,
    min_x: f64,
    max_x: f64,
) -> Option<PlotBounds> {
    let peaks = scan.peaks();
    let trace_min_x = peaks.get(0)?.mz;
    let trace_max_x = peaks
        .get(peaks.len().saturating_sub(1))
        .map(|peak| peak.mz)
        .unwrap_or(trace_min_x);
    let min_x = min_x.max(trace_min_x);
    let max_x = max_x.min(trace_max_x);
    if max_x <= min_x {
        return None;
    }

    let mut max_intensity = 0.0_f64;
    for peak in peaks.iter() {
        if peak.mz >= min_x && peak.mz <= max_x {
            max_intensity = max_intensity.max(f64::from(peak.intensity));
        }
    }

    if max_intensity <= 0.0 {
        max_intensity = peaks
            .iter()
            .fold(0.0_f64, |acc, peak| acc.max(f64::from(peak.intensity)));
    }

    let x_padding = axis_padding(min_x, max_x, 0.01, 0.01);
    let y_padding = axis_padding(0.0, max_intensity, 0.08, 1.0);

    Some(PlotBounds::from_min_max(
        [min_x - x_padding, 0.0],
        [max_x + x_padding, max_intensity + y_padding],
    ))
}

fn nearest_visible_trace_point<'a, R>(
    traces: &'a [RunTrace],
    plot_response: &PlotResponse<R>,
    pointer_pos: egui::Pos2,
) -> Option<(&'a RunTrace, usize)> {
    traces
        .iter()
        .filter(|trace| !trace.plot_points.is_empty())
        .flat_map(|trace| {
            trace
                .plot_points
                .iter()
                .enumerate()
                .map(move |(index, point)| {
                    let screen_pos = plot_response
                        .transform
                        .position_from_point(&PlotPoint::new(point[0], point[1]));
                    (trace, index, screen_pos.distance(pointer_pos))
                })
        })
        .min_by(|(_, _, distance_a), (_, _, distance_b)| distance_a.total_cmp(distance_b))
        .map(|(trace, index, _)| (trace, index))
}

fn nearest_spectrum_peak(peaks: &[(f64, f64)], target_mz: f64) -> Option<(f64, f64)> {
    peaks
        .iter()
        .copied()
        .min_by(|a, b| (a.0 - target_mz).abs().total_cmp(&(b.0 - target_mz).abs()))
}

fn trace_extents(points: &[[f64; 2]]) -> Option<(f64, f64, f64)> {
    let first = points.first()?;
    let mut min_x = first[0];
    let mut max_x = first[0];
    let mut max_y = first[1];

    for point in points.iter().skip(1) {
        min_x = min_x.min(point[0]);
        max_x = max_x.max(point[0]);
        max_y = max_y.max(point[1]);
    }

    Some((min_x, max_x, max_y))
}

fn interpolate_y_at_x(left: &[f64; 2], right: &[f64; 2], x: f64) -> Option<f64> {
    let x0 = left[0];
    let x1 = right[0];
    if x < x0.min(x1) || x > x0.max(x1) {
        return None;
    }
    if (x1 - x0).abs() <= f64::EPSILON {
        return Some(left[1].max(right[1]));
    }
    let t = (x - x0) / (x1 - x0);
    Some(left[1] + (right[1] - left[1]) * t)
}

fn run_color(run_index: usize) -> Color32 {
    RUN_COLORS[run_index % RUN_COLORS.len()]
}

fn feature_color(feature_index: usize) -> Color32 {
    RUN_COLORS[(feature_index * 3) % RUN_COLORS.len()]
}

fn qc_run_label(workspace: &RunWorkspace, mode: QcRunLabelMode) -> String {
    match mode {
        QcRunLabelMode::SampleName => workspace.run.display_name.clone(),
        QcRunLabelMode::Timestamp => workspace
            .run
            .run_timestamp_label()
            .unwrap_or_else(|| workspace.run.display_name.clone()),
    }
}

fn qc_run_axis_label(workspace: &RunWorkspace, mode: QcRunLabelMode) -> String {
    match mode {
        QcRunLabelMode::SampleName => workspace.run.display_name.clone(),
        QcRunLabelMode::Timestamp => workspace
            .run
            .run_timestamp_axis_label()
            .unwrap_or_else(|| workspace.run.display_name.clone()),
    }
}

fn axis_padding(min: f64, max: f64, fraction: f64, fallback: f64) -> f64 {
    let span = (max - min).abs();
    if span > f64::EPSILON {
        span * fraction
    } else {
        fallback.max(max.abs() * fraction)
    }
}
