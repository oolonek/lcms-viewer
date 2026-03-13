use mzdata::{
    meta::{FileMetadataConfig, MSDataFileMetadata},
    spectrum::{Chromatogram, Spectrum, SpectrumLike, SpectrumSummary},
};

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
    use super::{nearest_scan_ordinal, nearest_scan_ordinal_in_all_scans};
    use mzdata::spectrum::Spectrum;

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
}
