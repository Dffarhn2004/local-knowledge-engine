//! Optional offline local embeddings. No network download, no cloud API.
//! First encoder: `hashed_ngram_v1` packs installed from an owner-provided local directory.

use crate::error::LkeError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const PACK_FORMAT: &str = "lke-embedding-pack-v1";
pub const ALGORITHM_HASHED_NGRAM_V1: &str = "hashed_ngram_v1";
pub const WEIGHTS_MAGIC: &[u8; 8] = b"LKEEMB01";
pub const MAX_DIMENSIONS: usize = 1024;
pub const MIN_DIMENSIONS: usize = 32;
pub const DEFAULT_DIMENSIONS: usize = 256;
pub const MAX_INPUT_CHARS: usize = 4_096;
pub const MAX_VECTOR_SCAN: usize = 2_000;
pub const MAX_REINDEX_BATCH: usize = 100;
pub const MAX_PACK_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbeddingPackManifest {
    pub format: String,
    pub model_id: String,
    pub version: String,
    pub algorithm: String,
    pub dimensions: usize,
    pub license: String,
    pub license_note: String,
    pub weights_file: String,
    pub weights_sha256: String,
    pub approx_disk_bytes: u64,
    pub approx_memory_bytes: u64,
    pub max_input_chars: usize,
}

#[derive(Debug, Clone)]
pub struct LocalEncoder {
    pub model_key: String,
    #[allow(dead_code)]
    pub model_id: String,
    #[allow(dead_code)]
    pub version: String,
    #[allow(dead_code)]
    pub algorithm: String,
    pub dimensions: usize,
    #[allow(dead_code)]
    pub license: String,
    seed: u64,
    scales: Vec<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelCostReport {
    pub model_key: String,
    pub approx_disk_bytes: u64,
    pub approx_memory_bytes: u64,
    pub dimensions: usize,
    pub algorithm: String,
    pub license: String,
}

pub fn model_key(model_id: &str, version: &str) -> String {
    format!("{model_id}@{version}")
}

pub fn validate_manifest(manifest: &EmbeddingPackManifest) -> Result<(), LkeError> {
    if manifest.format != PACK_FORMAT {
        return Err(LkeError::Input(
            "embedding pack format must be lke-embedding-pack-v1".into(),
        ));
    }
    if manifest.algorithm != ALGORITHM_HASHED_NGRAM_V1 {
        return Err(LkeError::Input(format!(
            "unsupported embedding algorithm {}",
            manifest.algorithm
        )));
    }
    if !(MIN_DIMENSIONS..=MAX_DIMENSIONS).contains(&manifest.dimensions) {
        return Err(LkeError::Input(
            "embedding dimensions must be between 32 and 1024".into(),
        ));
    }
    if manifest.model_id.trim().is_empty()
        || manifest.model_id.len() > 128
        || !manifest
            .model_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err(LkeError::Input("invalid embedding model_id".into()));
    }
    if manifest.version.trim().is_empty()
        || manifest.version.len() > 64
        || !manifest
            .version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return Err(LkeError::Input("invalid embedding model version".into()));
    }
    if manifest.license.trim().is_empty() || manifest.license.len() > 128 {
        return Err(LkeError::Input("invalid embedding license".into()));
    }
    if manifest.license_note.len() > 2048 {
        return Err(LkeError::Input("embedding license note is too long".into()));
    }
    if manifest.weights_file != "weights.bin" {
        return Err(LkeError::Input(
            "embedding weights_file must be weights.bin".into(),
        ));
    }
    if manifest.weights_sha256.len() != 64
        || !manifest
            .weights_sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit())
    {
        return Err(LkeError::Input(
            "embedding weights_sha256 must be 64 hex chars".into(),
        ));
    }
    if manifest.max_input_chars == 0 || manifest.max_input_chars > MAX_INPUT_CHARS {
        return Err(LkeError::Input(
            "embedding max_input_chars must be 1..=4096".into(),
        ));
    }
    if manifest.approx_memory_bytes > 512 * 1024 * 1024 {
        return Err(LkeError::Quota(
            "embedding pack reports more than 512 MiB memory cost".into(),
        ));
    }
    Ok(())
}

pub fn create_hashed_ngram_pack(output_dir: &Path, dimensions: usize) -> Result<PathBuf, LkeError> {
    if !(MIN_DIMENSIONS..=MAX_DIMENSIONS).contains(&dimensions) {
        return Err(LkeError::Input(
            "embedding dimensions must be between 32 and 1024".into(),
        ));
    }
    fs::create_dir_all(output_dir)?;
    let seed = 0x4c4b_4545_4d42_5631_u64; // LKEEMBV1
    let mut weights = Vec::with_capacity(8 + 4 + 4 + 8 + dimensions * 4);
    weights.extend_from_slice(WEIGHTS_MAGIC);
    weights.extend_from_slice(&(dimensions as u32).to_le_bytes());
    weights.extend_from_slice(&256_u32.to_le_bytes());
    weights.extend_from_slice(&seed.to_le_bytes());
    for i in 0..dimensions {
        let scale = 0.75 + ((i as f32 * 0.017) % 0.5);
        weights.extend_from_slice(&scale.to_le_bytes());
    }
    let weights_path = output_dir.join("weights.bin");
    write_new_file(&weights_path, &weights)?;
    let weights_sha256 = hex_sha256(&weights);
    let approx_disk = (weights.len() + 512) as u64;
    let approx_memory = (dimensions * 4 * 3 + 1024 * 1024) as u64;
    let manifest = EmbeddingPackManifest {
        format: PACK_FORMAT.into(),
        model_id: "lke.hashed_ngram".into(),
        version: "1.0.0".into(),
        algorithm: ALGORITHM_HASHED_NGRAM_V1.into(),
        dimensions,
        license: "Apache-2.0".into(),
        license_note:
            "Local hashed-ngram encoder pack generated by LKE. No network download occurred."
                .into(),
        weights_file: "weights.bin".into(),
        weights_sha256,
        approx_disk_bytes: approx_disk,
        approx_memory_bytes: approx_memory,
        max_input_chars: MAX_INPUT_CHARS,
    };
    validate_manifest(&manifest)?;
    let manifest_path = output_dir.join("model.json");
    let body = serde_json::to_string_pretty(&manifest)?;
    write_new_file(manifest_path.as_path(), body.as_bytes())?;
    Ok(output_dir.to_path_buf())
}

pub fn load_pack_from_dir(dir: &Path) -> Result<(EmbeddingPackManifest, Vec<u8>), LkeError> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(LkeError::Input(
            "embedding pack path must be a directory".into(),
        ));
    }
    let manifest_path = dir.join("model.json");
    refuse_symlink(&manifest_path)?;
    let mut manifest_bytes = Vec::new();
    fs::File::open(&manifest_path)?
        .take(64 * 1024 + 1)
        .read_to_end(&mut manifest_bytes)?;
    if manifest_bytes.len() > 64 * 1024 {
        return Err(LkeError::Input("embedding model.json exceeds 64 KiB".into()));
    }
    let manifest: EmbeddingPackManifest = serde_json::from_slice(&manifest_bytes).map_err(|_| {
        LkeError::Input("embedding model.json is invalid".into())
    })?;
    validate_manifest(&manifest)?;
    let weights_path = dir.join(&manifest.weights_file);
    refuse_symlink(&weights_path)?;
    let mut weights = Vec::new();
    fs::File::open(&weights_path)?
        .take(MAX_PACK_BYTES + 1)
        .read_to_end(&mut weights)?;
    if weights.len() as u64 > MAX_PACK_BYTES {
        return Err(LkeError::Quota(
            "embedding weights exceed 32 MiB pack limit".into(),
        ));
    }
    let actual = hex_sha256(&weights);
    if actual != manifest.weights_sha256 {
        return Err(LkeError::Integrity(
            "embedding weights hash does not match manifest".into(),
        ));
    }
    parse_weights(&weights, manifest.dimensions)?;
    Ok((manifest, weights))
}

pub fn encoder_from_weights(
    manifest: &EmbeddingPackManifest,
    weights: &[u8],
) -> Result<LocalEncoder, LkeError> {
    let (seed, scales) = parse_weights(weights, manifest.dimensions)?;
    Ok(LocalEncoder {
        model_key: model_key(&manifest.model_id, &manifest.version),
        model_id: manifest.model_id.clone(),
        version: manifest.version.clone(),
        algorithm: manifest.algorithm.clone(),
        dimensions: manifest.dimensions,
        license: manifest.license.clone(),
        seed,
        scales,
    })
}

fn parse_weights(weights: &[u8], dimensions: usize) -> Result<(u64, Vec<f32>), LkeError> {
    let header = 8 + 4 + 4 + 8;
    if weights.len() < header + dimensions * 4 {
        return Err(LkeError::Integrity(
            "embedding weights are truncated".into(),
        ));
    }
    if &weights[0..8] != WEIGHTS_MAGIC {
        return Err(LkeError::Integrity(
            "embedding weights magic mismatch".into(),
        ));
    }
    let dim = u32::from_le_bytes(weights[8..12].try_into().unwrap()) as usize;
    let _buckets = u32::from_le_bytes(weights[12..16].try_into().unwrap());
    let seed = u64::from_le_bytes(weights[16..24].try_into().unwrap());
    if dim != dimensions {
        return Err(LkeError::Conflict(
            "embedding weights dimensions do not match manifest".into(),
        ));
    }
    let mut scales = Vec::with_capacity(dimensions);
    let mut offset = header;
    for _ in 0..dimensions {
        let value = f32::from_le_bytes(weights[offset..offset + 4].try_into().unwrap());
        if !value.is_finite() || value <= 0.0 {
            return Err(LkeError::Integrity(
                "embedding weights contain invalid scales".into(),
            ));
        }
        scales.push(value);
        offset += 4;
    }
    if weights.len() != offset {
        return Err(LkeError::Integrity(
            "embedding weights have unexpected trailing bytes".into(),
        ));
    }
    Ok((seed, scales))
}

impl LocalEncoder {
    pub fn embed_text(&self, title: &str, content: &str) -> Result<Vec<f32>, LkeError> {
        let mut text = String::new();
        text.push_str(title);
        text.push('\n');
        text.push_str(content);
        if text.chars().count() > MAX_INPUT_CHARS {
            text = text.chars().take(MAX_INPUT_CHARS).collect();
        }
        let mut vector = vec![0.0_f32; self.dimensions];
        let tokens = tokenize(&text);
        if tokens.is_empty() {
            return Ok(vector);
        }
        for token in tokens {
            let digest = keyed_hash(self.seed, token.as_bytes());
            let index = (digest as usize) % self.dimensions;
            let sign = if digest & 1 == 0 { 1.0_f32 } else { -1.0_f32 };
            vector[index] += sign * self.scales[index];
        }
        l2_normalize(&mut vector);
        Ok(vector)
    }
}

pub fn vector_to_bytes(vector: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vector.len() * 4);
    for value in vector {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

pub fn bytes_to_vector(bytes: &[u8], dimensions: usize) -> Result<Vec<f32>, LkeError> {
    if bytes.len() != dimensions * 4 {
        return Err(LkeError::Integrity(
            "stored embedding vector has incompatible dimensions".into(),
        ));
    }
    let mut vector = Vec::with_capacity(dimensions);
    for chunk in bytes.chunks_exact(4) {
        let value = f32::from_le_bytes(chunk.try_into().unwrap());
        if !value.is_finite() {
            return Err(LkeError::Integrity(
                "stored embedding vector is not finite".into(),
            ));
        }
        vector.push(value);
    }
    Ok(vector)
}

pub fn cosine_similarity(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() || left.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0_f32;
    for (a, b) in left.iter().zip(right.iter()) {
        dot += a * b;
    }
    if !dot.is_finite() {
        0.0
    } else {
        dot.clamp(-1.0, 1.0)
    }
}

pub fn cost_report(manifest: &EmbeddingPackManifest) -> ModelCostReport {
    ModelCostReport {
        model_key: model_key(&manifest.model_id, &manifest.version),
        approx_disk_bytes: manifest.approx_disk_bytes,
        approx_memory_bytes: manifest.approx_memory_bytes,
        dimensions: manifest.dimensions,
        algorithm: manifest.algorithm.clone(),
        license: manifest.license.clone(),
    }
}

pub fn install_pack_into_models(
    models_root: &Path,
    source_dir: &Path,
) -> Result<(EmbeddingPackManifest, PathBuf, ModelCostReport), LkeError> {
    let (manifest, weights) = load_pack_from_dir(source_dir)?;
    let report = cost_report(&manifest);
    let target = models_root
        .join(&manifest.model_id)
        .join(&manifest.version);
    if target.exists() {
        return Err(LkeError::Conflict(
            "embedding model version is already installed".into(),
        ));
    }
    fs::create_dir_all(&target)?;
    write_new_file(&target.join("weights.bin"), &weights)?;
    let body = serde_json::to_string_pretty(&manifest)?;
    write_new_file(&target.join("model.json"), body.as_bytes())?;
    Ok((manifest, target, report))
}

fn tokenize(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .map(|token| {
            token
                .chars()
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|token| token.chars().count() >= 2)
        .take(256)
        .collect()
}

fn keyed_hash(seed: u64, bytes: &[u8]) -> u64 {
    let mut hasher = Sha256::new();
    hasher.update(seed.to_le_bytes());
    hasher.update(bytes);
    let digest = hasher.finalize();
    u64::from_le_bytes(digest[0..8].try_into().unwrap())
}

fn l2_normalize(vector: &mut [f32]) {
    let mut sum = 0.0_f32;
    for value in vector.iter() {
        sum += value * value;
    }
    if sum <= f32::EPSILON {
        return;
    }
    let norm = sum.sqrt();
    for value in vector.iter_mut() {
        *value /= norm;
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn refuse_symlink(path: &Path) -> Result<(), LkeError> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Err(LkeError::Input(
            "embedding pack files must not be symlinks".into(),
        ));
    }
    if !meta.is_file() {
        return Err(LkeError::Input(
            "embedding pack path must be a regular file".into(),
        ));
    }
    Ok(())
}

fn write_new_file(path: &Path, content: &[u8]) -> Result<(), LkeError> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(content)?;
    file.sync_all()?;
    Ok(())
}
