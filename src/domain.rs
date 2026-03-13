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
    pub window: MzRange,
    pub scan_kind: TicTraceKind,
    pub points: Vec<[f64; 2]>,
    pub scan_ordinals: Vec<usize>,
}

impl ExtractedIonChromatogram {
    pub fn point_for_scan(&self, ordinal: usize) -> Option<[f64; 2]> {
        let index = self.scan_ordinals.binary_search(&ordinal).ok()?;
        self.points.get(index).copied()
    }

    pub fn label(&self) -> String {
        format!("Base-peak XIC {}", self.window.label())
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

    pub fn nearest_scan_ordinal_for_rt(
        &self,
        rt_minutes: f64,
        kind: TicTraceKind,
    ) -> Option<usize> {
        match kind {
            TicTraceKind::AllScans => nearest_scan_ordinal_in_all_scans(&self.scans, rt_minutes),
            TicTraceKind::Ms1Only => {
                nearest_scan_ordinal(&self.scans, &self.ms1_scan_ordinals, rt_minutes)
            }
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
            window,
            scan_kind: kind,
            points,
            scan_ordinals,
        }
    }
}

fn base_peak_intensity_in_window(scan: &Spectrum, window: MzRange) -> f32 {
    scan.peaks()
        .iter()
        .filter(|peak| window.contains(peak.mz))
        .fold(0.0_f32, |max_intensity, peak| {
            max_intensity.max(peak.intensity)
        })
}

pub fn nearest_scan_ordinal_in_all_scans(scans: &[Spectrum], rt_minutes: f64) -> Option<usize> {
    if scans.is_empty() {
        return None;
    }

    match scans.binary_search_by(|scan| scan.start_time().total_cmp(&rt_minutes)) {
        Ok(index) => Some(index),
        Err(0) => Some(0),
        Err(index) if index >= scans.len() => Some(scans.len() - 1),
        Err(index) => {
            let before = index - 1;
            let after = index;
            let nearest = if (rt_minutes - scans[before].start_time()).abs()
                <= (scans[after].start_time() - rt_minutes).abs()
            {
                before
            } else {
                after
            };
            Some(nearest)
        }
    }
}

pub fn nearest_scan_ordinal(
    scans: &[Spectrum],
    ms1_scan_ordinals: &[usize],
    rt_minutes: f64,
) -> Option<usize> {
    if ms1_scan_ordinals.is_empty() {
        return None;
    }

    match ms1_scan_ordinals
        .binary_search_by(|ordinal| scans[*ordinal].start_time().total_cmp(&rt_minutes))
    {
        Ok(index) => Some(ms1_scan_ordinals[index]),
        Err(0) => Some(ms1_scan_ordinals[0]),
        Err(index) if index >= ms1_scan_ordinals.len() => {
            Some(ms1_scan_ordinals[ms1_scan_ordinals.len() - 1])
        }
        Err(index) => {
            let before = ms1_scan_ordinals[index - 1];
            let after = ms1_scan_ordinals[index];
            let nearest = if (rt_minutes - scans[before].start_time()).abs()
                <= (scans[after].start_time() - rt_minutes).abs()
            {
                before
            } else {
                after
            };
            Some(nearest)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LoadedRun, MzRange, RunMetrics, TicTraceKind, nearest_scan_ordinal,
        nearest_scan_ordinal_in_all_scans,
    };
    use mzdata::spectrum::Spectrum;
    use mzpeaks::peak::CentroidPeak;

    #[test]
    fn nearest_scan_prefers_closest_point() {
        let ms1_scan_ordinals = vec![3, 4, 7];
        let mut scans = vec![Spectrum::default(); 8];
        scans[3]
            .description
            .acquisition
            .first_scan_mut()
            .unwrap()
            .start_time = 1.0;
        scans[4]
            .description
            .acquisition
            .first_scan_mut()
            .unwrap()
            .start_time = 2.0;
        scans[7]
            .description
            .acquisition
            .first_scan_mut()
            .unwrap()
            .start_time = 4.0;

        assert_eq!(
            nearest_scan_ordinal(&scans, &ms1_scan_ordinals, 0.8),
            Some(3)
        );
        assert_eq!(
            nearest_scan_ordinal(&scans, &ms1_scan_ordinals, 2.6),
            Some(4)
        );
        assert_eq!(
            nearest_scan_ordinal(&scans, &ms1_scan_ordinals, 3.6),
            Some(7)
        );
    }

    #[test]
    fn nearest_all_scan_prefers_closest_scan() {
        let mut scans = vec![Spectrum::default(); 3];
        scans[0]
            .description
            .acquisition
            .first_scan_mut()
            .unwrap()
            .start_time = 1.0;
        scans[1]
            .description
            .acquisition
            .first_scan_mut()
            .unwrap()
            .start_time = 2.0;
        scans[2]
            .description
            .acquisition
            .first_scan_mut()
            .unwrap()
            .start_time = 4.0;

        assert_eq!(nearest_scan_ordinal_in_all_scans(&scans, 0.8), Some(0));
        assert_eq!(nearest_scan_ordinal_in_all_scans(&scans, 2.6), Some(1));
        assert_eq!(nearest_scan_ordinal_in_all_scans(&scans, 3.6), Some(2));
    }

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
}
