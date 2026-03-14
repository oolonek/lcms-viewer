use mzdata::{
    meta::{FileMetadataConfig, MSDataFileMetadata},
    spectrum::{Chromatogram, Spectrum, SpectrumLike, SpectrumSummary},
};
use mzpeaks::Tolerance;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TicTraceKind {
    AllScans,
    Ms1Only,
}

impl TicTraceKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::AllScans => "All MS",
            Self::Ms1Only => "MS1 only",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MzRange {
    pub min_mz: f64,
    pub max_mz: f64,
}

impl MzRange {
    pub fn new(a: f64, b: f64) -> Option<Self> {
        if !a.is_finite() || !b.is_finite() {
            return None;
        }

        let min_mz = a.min(b);
        let max_mz = a.max(b);
        (max_mz > min_mz).then_some(Self { min_mz, max_mz })
    }

    pub fn from_center_tolerance(center_mz: f64, tolerance: Tolerance) -> Option<Self> {
        if !center_mz.is_finite() || center_mz <= 0.0 {
            return None;
        }

        let (min_mz, max_mz) = tolerance.bounds(center_mz);
        Self::new(min_mz, max_mz)
    }

    pub fn contains(self, mz: f64) -> bool {
        mz >= self.min_mz && mz <= self.max_mz
    }

    pub fn center(self) -> f64 {
        (self.min_mz + self.max_mz) * 0.5
    }

    pub fn label(self) -> String {
        format!("{:.4}-{:.4} m/z", self.min_mz, self.max_mz)
    }
}

#[derive(Clone, Debug)]
pub struct ExtractedIonChromatogram {
    pub points: Vec<[f64; 2]>,
    pub scan_ordinals: Vec<usize>,
}

impl ExtractedIonChromatogram {
    pub fn point_for_scan(&self, ordinal: usize) -> Option<[f64; 2]> {
        let index = self.scan_ordinals.binary_search(&ordinal).ok()?;
        self.points.get(index).copied()
    }
}

#[derive(Clone, Debug, Default)]
pub struct RunMetrics {
    pub total_scans: usize,
    pub ms1_scans: usize,
    pub msn_scans: usize,
    pub rt_range_minutes: Option<(f64, f64)>,
}

#[derive(Clone, Debug)]
pub struct LoadedRun {
    pub display_name: String,
    pub metadata: FileMetadataConfig,
    pub metrics: RunMetrics,
    pub chromatogram: Option<Chromatogram>,
    pub ms1_scan_ordinals: Vec<usize>,
    pub scans: Vec<Spectrum>,
    pub scan_summaries: Vec<SpectrumSummary>,
}

impl LoadedRun {
    pub fn scan(&self, ordinal: usize) -> Option<&Spectrum> {
        self.scans.get(ordinal)
    }

    pub fn scan_summary(&self, ordinal: usize) -> Option<&SpectrumSummary> {
        self.scan_summaries.get(ordinal)
    }

    pub fn first_ms1_ordinal(&self) -> Option<usize> {
        self.ms1_scan_ordinals.first().copied()
    }

    pub fn source_name(&self) -> &str {
        self.metadata
            .source_file_name()
            .unwrap_or(self.display_name.as_str())
    }

    pub fn tic_points(&self, kind: TicTraceKind) -> Vec<[f64; 2]> {
        match kind {
            TicTraceKind::AllScans => self
                .scans
                .iter()
                .enumerate()
                .filter_map(|(ordinal, scan)| {
                    self.scan_summary(ordinal)
                        .map(|summary| [scan.start_time(), f64::from(summary.tic)])
                })
                .collect(),
            TicTraceKind::Ms1Only => self
                .ms1_scan_ordinals
                .iter()
                .filter_map(|ordinal| {
                    let scan = self.scan(*ordinal)?;
                    let summary = self.scan_summary(*ordinal)?;
                    Some([scan.start_time(), f64::from(summary.tic)])
                })
                .collect(),
        }
    }

    pub fn includes_scan_in_tic(&self, kind: TicTraceKind, ordinal: usize) -> bool {
        match kind {
            TicTraceKind::AllScans => ordinal < self.scans.len(),
            TicTraceKind::Ms1Only => self.ms1_scan_ordinals.contains(&ordinal),
        }
    }

    pub fn extract_base_peak_chromatogram(
        &self,
        kind: TicTraceKind,
        window: MzRange,
    ) -> ExtractedIonChromatogram {
        let mut points = Vec::new();
        let mut scan_ordinals = Vec::new();

        match kind {
            TicTraceKind::AllScans => {
                for (ordinal, scan) in self.scans.iter().enumerate() {
                    points.push([
                        scan.start_time(),
                        f64::from(base_peak_intensity_in_window(scan, window)),
                    ]);
                    scan_ordinals.push(ordinal);
                }
            }
            TicTraceKind::Ms1Only => {
                for &ordinal in &self.ms1_scan_ordinals {
                    if let Some(scan) = self.scan(ordinal) {
                        points.push([
                            scan.start_time(),
                            f64::from(base_peak_intensity_in_window(scan, window)),
                        ]);
                        scan_ordinals.push(ordinal);
                    }
                }
            }
        }

        ExtractedIonChromatogram {
            points,
            scan_ordinals,
        }
    }

    pub fn nearest_associated_ms2_for_peak(
        &self,
        precursor_scan_ordinal: usize,
        target_mz: f64,
        tolerance: Tolerance,
    ) -> Option<usize> {
        let precursor_scan = self.scan(precursor_scan_ordinal)?;
        let precursor_id = precursor_scan.id();
        let precursor_rt = precursor_scan.start_time();
        let cycle_end = self
            .ms1_scan_ordinals
            .iter()
            .copied()
            .find(|ordinal| *ordinal > precursor_scan_ordinal)
            .unwrap_or(self.scans.len());

        self.best_ms2_candidate(
            (precursor_scan_ordinal + 1)..cycle_end,
            precursor_id,
            precursor_rt,
            target_mz,
            tolerance,
        )
        .or_else(|| {
            self.best_ms2_candidate(
                (precursor_scan_ordinal + 1)..self.scans.len(),
                precursor_id,
                precursor_rt,
                target_mz,
                tolerance,
            )
        })
    }

    fn best_ms2_candidate(
        &self,
        ordinals: std::ops::Range<usize>,
        precursor_id: &str,
        precursor_rt: f64,
        target_mz: f64,
        tolerance: Tolerance,
    ) -> Option<usize> {
        let mut best_candidate: Option<(usize, bool, f64, f64)> = None;

        for ordinal in ordinals {
            let Some(scan) = self.scan(ordinal) else {
                continue;
            };
            if scan.ms_level() != 2 {
                continue;
            }
            let Some(precursor) = scan.description.precursor.first() else {
                continue;
            };

            let matches_parent = precursor.precursor_id.as_deref() == Some(precursor_id);
            let Some(precursor_target) = precursor_display_mz(precursor) else {
                continue;
            };
            if !tolerance.test(target_mz, precursor_target) {
                continue;
            }
            let mz_distance = (precursor_target - target_mz).abs();
            let rt_distance = (scan.start_time() - precursor_rt).abs();
            let candidate = (ordinal, matches_parent, mz_distance, rt_distance);

            if best_candidate
                .as_ref()
                .is_none_or(|best| is_better_ms2_candidate(&candidate, best))
            {
                best_candidate = Some(candidate);
            }
        }

        best_candidate.map(|candidate| candidate.0)
    }
}

fn is_better_ms2_candidate(
    candidate: &(usize, bool, f64, f64),
    best: &(usize, bool, f64, f64),
) -> bool {
    if candidate.2 != best.2 {
        return candidate.2 < best.2;
    }
    if candidate.1 != best.1 {
        return candidate.1 && !best.1;
    }
    if candidate.3 != best.3 {
        return candidate.3 < best.3;
    }
    candidate.0 < best.0
}

fn precursor_display_mz(precursor: &mzdata::spectrum::Precursor) -> Option<f64> {
    precursor.ions.first().map(|ion| ion.mz).or_else(|| {
        (precursor.isolation_window.target > 0.0)
            .then_some(f64::from(precursor.isolation_window.target))
    })
}

fn base_peak_intensity_in_window(scan: &Spectrum, window: MzRange) -> f32 {
    scan.peaks()
        .iter()
        .filter(|peak| window.contains(peak.mz))
        .fold(0.0_f32, |max_intensity, peak| {
            max_intensity.max(peak.intensity)
        })
}

#[cfg(test)]
mod tests {
    use super::{LoadedRun, MzRange, RunMetrics, TicTraceKind};
    use mzdata::spectrum::{IsolationWindow, Precursor, Spectrum};
    use mzpeaks::Tolerance;
    use mzpeaks::peak::CentroidPeak;

    #[test]
    fn extracted_chromatogram_uses_base_peak_in_window() {
        let mut scans = vec![
            Spectrum::default(),
            Spectrum::default(),
            Spectrum::default(),
        ];
        for (index, scan) in scans.iter_mut().enumerate() {
            scan.description.ms_level = if index == 1 { 2 } else { 1 };
            scan.description.index = index;
            scan.description
                .acquisition
                .first_scan_mut()
                .unwrap()
                .start_time = index as f64 + 1.0;
        }

        scans[0].peaks = Some(
            vec![
                CentroidPeak::new(100.0, 10.0, 0),
                CentroidPeak::new(100.01, 25.0, 1),
                CentroidPeak::new(300.0, 5.0, 2),
            ]
            .into_iter()
            .collect(),
        );
        scans[1].peaks = Some(
            vec![
                CentroidPeak::new(100.005, 50.0, 0),
                CentroidPeak::new(200.0, 20.0, 1),
            ]
            .into_iter()
            .collect(),
        );
        scans[2].peaks = Some(
            vec![
                CentroidPeak::new(150.0, 40.0, 0),
                CentroidPeak::new(100.002, 15.0, 1),
            ]
            .into_iter()
            .collect(),
        );

        let run = LoadedRun {
            display_name: "test".to_string(),
            metadata: Default::default(),
            metrics: RunMetrics {
                total_scans: 3,
                ms1_scans: 2,
                msn_scans: 1,
                rt_range_minutes: Some((1.0, 3.0)),
            },
            chromatogram: None,
            ms1_scan_ordinals: vec![0, 2],
            scans,
            scan_summaries: Vec::new(),
        };

        let window = MzRange::new(99.99, 100.02).unwrap();
        let xic_all = run.extract_base_peak_chromatogram(TicTraceKind::AllScans, window);
        assert_eq!(xic_all.points, vec![[1.0, 25.0], [2.0, 50.0], [3.0, 15.0]]);

        let xic_ms1 = run.extract_base_peak_chromatogram(TicTraceKind::Ms1Only, window);
        assert_eq!(xic_ms1.scan_ordinals, vec![0, 2]);
        assert_eq!(xic_ms1.points, vec![[1.0, 25.0], [3.0, 15.0]]);
        assert_eq!(xic_ms1.point_for_scan(2), Some([3.0, 15.0]));
        assert_eq!(xic_ms1.point_for_scan(1), None);
    }

    #[test]
    fn nearest_associated_ms2_prefers_matching_cycle_and_precursor() {
        let mut scans = vec![
            Spectrum::default(),
            Spectrum::default(),
            Spectrum::default(),
            Spectrum::default(),
        ];

        for (index, scan) in scans.iter_mut().enumerate() {
            scan.description.index = index;
            scan.description.id = format!("scan={}", index + 1);
            scan.description.ms_level = if index == 0 || index == 3 { 1 } else { 2 };
            scan.description
                .acquisition
                .first_scan_mut()
                .unwrap()
                .start_time = index as f64;
        }

        scans[1].description.precursor.push(Precursor {
            precursor_id: Some("scan=1".to_string()),
            isolation_window: IsolationWindow::around(100.0, 0.5),
            ..Default::default()
        });
        scans[2].description.precursor.push(Precursor {
            precursor_id: Some("scan=1".to_string()),
            isolation_window: IsolationWindow::around(300.0, 0.5),
            ..Default::default()
        });

        let run = LoadedRun {
            display_name: "test".to_string(),
            metadata: Default::default(),
            metrics: RunMetrics {
                total_scans: 4,
                ms1_scans: 2,
                msn_scans: 2,
                rt_range_minutes: Some((0.0, 3.0)),
            },
            chromatogram: None,
            ms1_scan_ordinals: vec![0, 3],
            scans,
            scan_summaries: Vec::new(),
        };

        assert_eq!(
            run.nearest_associated_ms2_for_peak(0, 100.1, Tolerance::Da(0.5)),
            Some(1)
        );
        assert_eq!(
            run.nearest_associated_ms2_for_peak(0, 299.9, Tolerance::Da(0.5)),
            Some(2)
        );
        assert_eq!(
            run.nearest_associated_ms2_for_peak(0, 250.0, Tolerance::Da(0.1)),
            None
        );
    }
}
