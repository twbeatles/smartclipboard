//! SHA-256 helpers (Single Responsibility: hex + file hashing).

use std::fs;
use std::io::Read;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::errors::{AppError, Result};

use super::constants::ARTIFACT_CHUNK_BYTES;

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

pub(crate) fn verify_file_sha256(path: &Path, expected_hex: &str) -> Result<bool> {
    let mut file = fs::File::open(path)
        .map_err(|e| AppError::Internal(format!("Cannot read file for hashing: {}", e)))?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; ARTIFACT_CHUNK_BYTES];
    loop {
        let read = file
            .read(&mut chunk)
            .map_err(|e| AppError::Internal(format!("Cannot read file for hashing: {}", e)))?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(hex_encode(&hasher.finalize()) == expected_hex.to_lowercase())
}
