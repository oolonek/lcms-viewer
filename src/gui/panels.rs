use eframe::egui::{self, Color32, PointerButton, RichText};
use egui_plot::{Bar, BarChart, CoordinatesFormatter, Legend, Line, Plot, Points, VLine};
use mzdata::{meta::MSDataFileMetadata, spectrum::SpectrumLike};

use crate::domain::{LoadedRun, TicTraceKind};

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
    tic_trace_kind: &mut TicTraceKind,
) -> Option<usize> {
    ui.heading("Chromatogram");
    ui.horizontal(|ui| {
        ui.label("TIC mode:");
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
    ui.label("Click to select a scan. Drag a rectangle to zoom. Double-click to reset.");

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

    let line_points = run.tic_points(*tic_trace_kind);

    let plot_response = locked_zoom_plot("chromatogram_plot", 260.0)
        .legend(Legend::default())
        .coordinates_formatter(
            egui_plot::Corner::LeftTop,
            CoordinatesFormatter::with_decimals(3),
        )
        .show(ui, |plot_ui| {
            plot_ui.line(Line::new("MS1 TIC", line_points).color(Color32::from_rgb(18, 124, 168)));

            if let Some(scan) = selected_scan {
                plot_ui.vline(
                    VLine::new("Selected RT", scan.start_time())
                        .color(Color32::from_rgb(196, 74, 41))
                        .width(2.0),
                );
            }

            if let Some(point) = selected_point {
                plot_ui.points(
                    Points::new("Selected scan", vec![point])
                        .color(Color32::from_rgb(196, 74, 41))
                        .radius(4.5),
                );
            }

            plot_ui.pointer_coordinate()
        });

    if plot_response.response.clicked() {
        plot_response
            .inner
            .and_then(|pointer| run.nearest_scan_ordinal_for_rt(pointer.x, *tic_trace_kind))
    } else {
        None
    }
}

pub fn spectrum_panel(ui: &mut egui::Ui, run: &LoadedRun, selected_scan_ordinal: usize) {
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
    ui.label("Drag a rectangle to zoom. Double-click to reset.");

    let bars: Vec<Bar> = scan
        .peaks()
        .iter()
        .map(|point| {
            Bar::new(point.mz, f64::from(point.intensity)).width(estimated_bar_width(scan))
        })
        .collect();

    locked_zoom_plot("spectrum_plot", 340.0)
        .legend(Legend::default())
        .coordinates_formatter(
            egui_plot::Corner::LeftTop,
            CoordinatesFormatter::with_decimals(3),
        )
        .show(ui, |plot_ui| {
            plot_ui.bar_chart(
                BarChart::new("Intensity", bars)
                    .color(Color32::from_rgb(42, 157, 143))
                    .name("Spectrum"),
            );
        });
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

fn estimated_bar_width(scan: &mzdata::spectrum::Spectrum) -> f64 {
    let peaks = scan.peaks();
    if peaks.len() < 2 {
        return 0.05;
    }

    let min_mz = peaks.get(0).map(|point| point.mz).unwrap_or(0.0);
    let max_mz = peaks
        .get(peaks.len().saturating_sub(1))
        .map(|point| point.mz)
        .unwrap_or(min_mz);
    let span = (max_mz - min_mz).abs();

    (span / peaks.len() as f64 * 0.75).max(0.01)
}

fn locked_zoom_plot<'a>(id: &'a str, height: f32) -> Plot<'a> {
    Plot::new(id)
        .height(height)
        .allow_drag(false)
        .allow_scroll(false)
        .allow_zoom(false)
        .allow_axis_zoom_drag(false)
        .allow_boxed_zoom(true)
        .boxed_zoom_pointer_button(PointerButton::Primary)
        .allow_double_click_reset(true)
}
