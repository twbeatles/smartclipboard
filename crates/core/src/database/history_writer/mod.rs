//! History write path (add/merge, flags, trash, retention, titles).
//!
//! Split by responsibility (SOLID/SRP): `helpers` owns timestamps and tag
//! merging, `items` inserts and merges rows, `flags` edits per-row flags,
//! `trash` owns the 7-day soft-delete lifecycle, `limits` enforces
//! retention caps, `titles` writes back fetched page titles. All methods
//! stay inherent on [`crate::database::Database`], so callers are unchanged.

mod flags;
mod helpers;
mod items;
mod limits;
mod titles;
mod trash;
