use std::path::Path;

use anyhow::{Context, Result};
use mzdata::{
    MzMLReader,
    meta::FileMetadataConfig,
    prelude::*,
    spectrum::{ChromatogramLike, SpectrumLike},
};

use crate::domain::{LoadedRun, RunMetrics};

pub fn load_run_from_path(path: impl AsRef<Path>) -> Result<LoadedRun> {
    let path = path.as_ref();
    let mut reader = MzMLReader::open_path(path)
        .with_context(|| format!("failed to open mzML file at {}", path.display()))?;

    let metadata = FileMetadataConfig::from(&reader);
    let chromatogram = reader.get_chromatogram_by_id("TIC").or_else(|| {
        reader
            .iter_chromatograms()
            .find(|chrom| chrom.is_ion_current())
    });

    let display_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.display().to_string());

    let mut scans = Vec::with_capacity(reader.len());
    let mut scan_summaries = Vec::with_capacity(reader.len());
    let mut ms1_scan_ordinals = Vec::new();
    let mut min_rt = f64::INFINITY;
    let mut max_rt = f64::NEG_INFINITY;
    let mut ms1_scans = 0usize;

    for spectrum in reader {
        let summary = spectrum.peaks().fetch_summaries();
        let ordinal = scans.len();
        let rt_minutes = spectrum.start_time();

        min_rt = min_rt.min(rt_minutes);
        max_rt = max_rt.max(rt_minutes);

        if spectrum.ms_level() == 1 {
            ms1_scans += 1;
            ms1_scan_ordinals.push(ordinal);
        }

        scans.push(spectrum);
        scan_summaries.push(summary);
    }

    let total_scans = scans.len();
    let metrics = RunMetrics {
        total_scans,
        ms1_scans,
        msn_scans: total_scans.saturating_sub(ms1_scans),
        rt_range_minutes: if total_scans == 0 {
            None
        } else {
            Some((min_rt, max_rt))
        },
    };

    Ok(LoadedRun {
        display_name,
        metadata,
        metrics,
        chromatogram,
        ms1_scan_ordinals,
        scans,
        scan_summaries,
    })
}
