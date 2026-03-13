# Contributing Notes

## Reuse decisions

This viewer should prefer `mzdata` and `mzpeaks` types whenever the data already exists in those
crates in a form that maps cleanly to the GUI.

The current code intentionally reuses:

- `mzdata::spectrum::Spectrum` for loaded scans.
- `mzdata::spectrum::SpectrumSummary` for cached TIC/base-peak/count summaries.
- `mzdata::spectrum::Chromatogram` for the native TIC chromatogram when the mzML contains one.
- `mzdata::meta::FileMetadataConfig` for file-level metadata copied from the reader.
- `mzdata` traits such as `SpectrumLike`, `ChromatogramLike`, and `MSDataFileMetadata` in the
  loader and GUI.

## Local-only types

Only one viewer-specific data-model type remains, plus one local aggregate container:

- `RunMetrics`
  Why it stays local:
  The GUI needs a compact derived summary for `total_scans`, `ms1_scans`, `msn_scans`, and the RT
  range. `mzdata` exposes the raw metadata and spectra needed to compute this, but it does not
  provide this viewer-oriented aggregate as a first-class type.

- `LoadedRun`
  Why it stays local:
  This is not an alternative scientific data model. It is only the GUI's aggregate container that
  groups reused native types (`Spectrum`, `SpectrumSummary`, `Chromatogram`, `FileMetadataConfig`)
  with the one viewer-specific derived structure above.

For MS1 scan selection we now keep only a `Vec<usize>` of MS1 scan ordinals and use
`SpectrumLike::start_time()` as the source of truth for scan-to-time mapping.

These local types are intentionally derived, not alternative representations of the mzML payload.

## Propose to mzdata

Potential upstream contributions that look worthwhile after this reuse pass:

1. Fix the latest `docs.rs` build for `mzdata`
   The latest crate version is difficult to explore from rendered docs because the `docs.rs`
   latest page currently fails to build. The source is available, but API discovery is worse than
   it should be.

2. Add a paired chromatogram point iterator
   `ChromatogramLike` exposes `time()` and `intensity()` separately. A helper such as
   `iter_time_intensity()` or `points()` would reduce boilerplate in plotting clients and avoid
   repeating `zip(time(), intensity())` everywhere.

3. Add a read-only spectrum summary helper on `SpectrumLike`
   Today the common ergonomic path is `spectrum.peaks().fetch_summaries()`. A direct helper like
   `spectrum.summary()` on `SpectrumLike` would make client code clearer and surface an already
   central concept in the API.

## Guardrail

If a future change introduces a new local struct that duplicates fields already present on
`mzdata::spectrum::Spectrum`, `mzdata::spectrum::Chromatogram`, `mzdata::spectrum::SpectrumSummary`,
or `mzdata::meta::FileMetadataConfig`, treat that as a design smell and justify it explicitly in
the PR.
