//! Database import/export (dual-format read, remap-by-name, FILE rebuild).
//!
//! Split by responsibility (SOLID/SRP): `types` owns payload shapes,
//! `limits` owns size caps, `backup` owns the pre-import safety copy,
//! `normalize` coerces stored values, `import_shared` owns upserts used by
//! both importers, `import_json`/`import_csv` own each input layout, and
//! `export_json`/`export_csv`/`export_markdown` own each output layout.
//! Re-exported here so `crate::import_export::{import_from_json, ...}`
//! keeps working with no caller changes.

mod backup;
mod export_csv;
mod export_json;
mod export_markdown;
mod import_csv;
mod import_json;
mod import_shared;
mod limits;
mod normalize;
mod types;

pub use export_csv::export_to_csv;
pub use export_json::export_to_json;
pub use export_markdown::export_to_markdown;
pub use import_csv::import_from_csv;
pub use import_json::import_from_json;
pub use limits::{
    check_export_size, check_import_size, export_size_estimate, MAX_EXPORT_BYTES, MAX_IMPORT_BYTES,
};
pub use types::{ExportData, ExportHistoryItem};
