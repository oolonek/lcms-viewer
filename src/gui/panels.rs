use eframe::egui::{self, Align2, Color32, PointerButton, RichText, Stroke, TextStyle};
use egui_plot::{Legend, Line, Plot, PlotBounds, PlotPoint, PlotResponse, Points, VLine};
use mzdata::{meta::MSDataFileMetadata, spectrum::SpectrumLike};

use crate::domain::{LoadedRun, MzRange, TicTraceKind};
use crate::gui::{ChromatogramMode, HorizontalDragState, PlotZoomState, XicState};

pub fn scan_sidebar(
    ui: &mut egui::Ui,
    run: &LoadedRun,
    selected_scan_ordinal: usize,
) -> Option<usize> {
    let mut next_selection = None;

    ui.heading("Run Summary");
    ui.label(format!("Source file: {}", run.source_name()));
    ui.label(format!("Total scans: {}", run.metrics.total_scans));
    ui.label(format!("MS1 scans: {}", run.metrics.ms1_scans));
    ui.label(format!("MSn scans: {}", run.metrics.msn_scans));
    ui.label(format!(
        "Native TIC in file: {}",
        if run.chromatogram.is_some() {
            "yes"
        } else {
            "no"
        }
    ));
    if let Some((rt_min, rt_max)) = run.metrics.rt_range_minutes {
        ui.label(format!("RT range: {:.2} - {:.2} min", rt_min, rt_max));
    }
    if let Some(run_id) = run
        .metadata
        .run_description()
        .and_then(|run_description| run_description.id.as_deref())
    {
        ui.label(format!("Run ID: {}", run_id));
    }

    ui.separator();
    ui.heading("Scans");

    egui::ScrollArea::vertical().show(ui, |ui| {
        for (ordinal, scan) in run.scans.iter().enumerate() {
            let summary = run
                .scan_summary(ordinal)
                .expect("scan and summary vectors must stay aligned");
            let label = format!(
                "#{:04}  MS{}  {:.2} min  TIC {:.2e}",
                ordinal,
                scan.ms_level(),
                scan.start_time(),
                summary.tic
            );
            if ui
                .selectable_label(ordinal == selected_scan_ordinal, label)
                .clicked()
            {
                next_selection = Some(ordinal);
            }
        }
    });

    next_selection
}

pub fn chromatogram_panel(
    ui: &mut egui::Ui,
    run: &LoadedRun,
    selected_scan_ordinal: usize,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: &mut TicTraceKind,
    show_grid: bool,
    zoom_state: &mut PlotZoomState,
    xic_state: &mut XicState,
) -> Option<usize> {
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
                    match xic_state.apply_range_inputs(run, *tic_trace_kind) {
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
                    match xic_state.apply_center_ppm_inputs(run, *tic_trace_kind) {
                        Ok(()) => zoom_state.bounds = None,
                        Err(err) => xic_state.error = Some(err),
                    }
                }
            });
            if let Some(trace) = &xic_state.trace {
                ui.label(format!("Active XIC: {}", trace.label()));
            } else {
                ui.label("No active XIC. Enter a range or Shift-drag in the spectrum.");
            }
            if let Some(error) = &xic_state.error {
                ui.colored_label(Color32::from_rgb(180, 64, 32), error);
            }
        });
    }
    ui.label("Click to select a scan. Drag a rectangle to zoom. Double-click to reset.");

    let (trace_label, line_points, selected_point) = match *chromatogram_mode {
        ChromatogramMode::Tic => {
            let selected_scan = run.scan(selected_scan_ordinal);
            let selected_point = selected_scan.and_then(|scan| {
                let summary = run
                    .scan_summary(selected_scan_ordinal)
                    .expect("scan and summary vectors must stay aligned");
                if run.includes_scan_in_tic(*tic_trace_kind, selected_scan_ordinal) {
                    Some([scan.start_time(), f64::from(summary.tic)])
                } else {
                    None
                }
            });
            (
                format!("{} TIC", tic_trace_kind.label()),
                run.tic_points(*tic_trace_kind),
                selected_point,
            )
        }
        ChromatogramMode::Xic => {
            let trace = xic_state.trace.as_ref();
            (
                trace
                    .map(|trace| trace.label())
                    .unwrap_or_else(|| "XIC".to_owned()),
                trace.map(|trace| trace.points.clone()).unwrap_or_default(),
                trace.and_then(|trace| trace.point_for_scan(selected_scan_ordinal)),
            )
        }
    };

    let full_bounds = points_bounds(&line_points, true);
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

            if !line_points.is_empty() {
                plot_ui.line(
                    Line::new(trace_label.clone(), line_points.clone())
                        .allow_hover(false)
                        .color(Color32::from_rgb(18, 124, 168)),
                );
            }

            if let Some(scan) = run.scan(selected_scan_ordinal) {
                plot_ui.vline(
                    VLine::new("Selected RT", scan.start_time())
                        .allow_hover(false)
                        .color(Color32::from_rgb(196, 74, 41))
                        .width(2.0),
                );
            }

            if let Some(point) = selected_point {
                plot_ui.points(
                    Points::new("Selected scan", vec![point])
                        .allow_hover(false)
                        .color(Color32::from_rgb(196, 74, 41))
                        .radius(4.5),
                );
            }
        });

    if let Some(pointer) = plot_response
        .response
        .hover_pos()
        .map(|position| plot_response.transform.value_from_position(position))
        && let Some(point) = nearest_trace_point(&line_points, pointer.x)
    {
        paint_data_label(
            ui,
            &plot_response,
            PlotPoint::new(point[0], point[1]),
            format!("RT: {:.3} min\nI: {:.3e}", point[0], point[1]),
            Color32::from_rgb(18, 124, 168),
        );
    }

    let interaction = handle_manual_plot_interaction(
        ui,
        &plot_response,
        zoom_state,
        PointerButton::Primary,
        |min_x, max_x| trace_bounds_for_x_range(&line_points, min_x, max_x, true),
    );

    interaction.clicked_data_point.and_then(|pointer| {
        (!interaction.zoom_applied)
            .then(|| run.nearest_scan_ordinal_for_rt(pointer.x, *tic_trace_kind))
            .flatten()
    })
}

pub fn spectrum_panel(
    ui: &mut egui::Ui,
    run: &LoadedRun,
    selected_scan_ordinal: usize,
    zoom_state: &mut PlotZoomState,
    chromatogram_mode: &mut ChromatogramMode,
    tic_trace_kind: TicTraceKind,
    show_grid: bool,
    xic_state: &mut XicState,
) {
    ui.add_space(8.0);
    ui.separator();
    ui.add_space(8.0);

    let Some(scan) = run.scan(selected_scan_ordinal) else {
        ui.label("No scan selected.");
        return;
    };
    let summary = run
        .scan_summary(selected_scan_ordinal)
        .expect("scan and summary vectors must stay aligned");

    ui.heading("Spectrum");
    ui.label(RichText::new(scan_summary(selected_scan_ordinal, scan, summary)).monospace());
    ui.label(
        "Drag to zoom. Shift-drag horizontally to define an XIC window. Double-click to reset.",
    );

    let full_bounds = spectrum_bounds(scan);
    let zoom_bounds = zoom_state.bounds.or(full_bounds);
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

    if let Some(trace) = &xic_state.trace {
        paint_active_mass_window(ui, &plot_response, trace.window);
    }
    paint_spectrum_sticks(ui, &plot_response, scan);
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
                Color32::from_rgb(42, 157, 143),
            );
        }
    }
    if let Some(window) =
        handle_horizontal_mass_range_selection(ui, &plot_response, &mut xic_state.drag_state)
    {
        xic_state.activate_window(run, tic_trace_kind, window);
        *chromatogram_mode = ChromatogramMode::Xic;
    }

    let mass_selection_active =
        xic_state.drag_state.start.is_some() || ui.input(|input| input.modifiers.shift);
    if !mass_selection_active {
        let _ = handle_manual_plot_interaction(
            ui,
            &plot_response,
            zoom_state,
            PointerButton::Primary,
            |min_x, max_x| spectrum_bounds_for_x_range(scan, min_x, max_x),
        );
    }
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
) {
    let transform = &plot_response.transform;
    let bounds = transform.bounds();
    let min_mz = bounds.min()[0];
    let max_mz = bounds.max()[0];
    let max_intensity = bounds.max()[1];
    let painter = ui.painter().with_clip_rect(*transform.frame());
    let stroke = Stroke::new(1.8, Color32::from_rgb(42, 157, 143));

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
        {
            if zoom_state.drag_start.is_some() {
                zoom_state.drag_current = Some(pointer);
            }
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
                    egui::Color32::from_rgba_unmultiplied(50, 120, 220, 30),
                );
                painter.rect_stroke(
                    selection_rect,
                    0.0,
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(50, 120, 220)),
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
    }

    if plot_response.response.double_clicked() {
        zoom_state.bounds = None;
        zoom_state.drag_start = None;
        zoom_state.drag_current = None;
        interaction.clicked_data_point = None;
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

fn nearest_trace_point(points: &[[f64; 2]], target_x: f64) -> Option<[f64; 2]> {
    points
        .iter()
        .copied()
        .min_by(|a, b| (a[0] - target_x).abs().total_cmp(&(b[0] - target_x).abs()))
}

fn nearest_spectrum_peak(peaks: &[(f64, f64)], target_mz: f64) -> Option<(f64, f64)> {
    peaks
        .iter()
        .copied()
        .min_by(|a, b| (a.0 - target_mz).abs().total_cmp(&(b.0 - target_mz).abs()))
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
    include_zero_y: bool,
) -> Option<PlotBounds> {
    let (trace_min_x, trace_max_x, trace_max_y) = trace_extents(points)?;
    let min_x = min_x.max(trace_min_x);
    let max_x = max_x.min(trace_max_x);
    if max_x <= min_x {
        return None;
    }

    let mut max_y = 0.0_f64;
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

    let y_min = if include_zero_y { 0.0 } else { max_y };
    let x_padding = axis_padding(min_x, max_x, 0.01, 0.01);
    let y_padding = axis_padding(y_min, max_y, 0.08, 1.0);

    Some(PlotBounds::from_min_max(
        [
            min_x - x_padding,
            if include_zero_y {
                0.0
            } else {
                y_min - y_padding
            },
        ],
        [max_x + x_padding, max_y + y_padding],
    ))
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

fn axis_padding(min: f64, max: f64, fraction: f64, fallback: f64) -> f64 {
    let span = (max - min).abs();
    if span > f64::EPSILON {
        span * fraction
    } else {
        fallback.max(max.abs() * fraction)
    }
}
