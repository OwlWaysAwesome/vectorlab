use std::{
    collections::VecDeque,
    sync::{Mutex, OnceLock},
};

use sha2::{Digest, Sha256};

use super::{validate_uncached, ValidationOptions, ValidationResult};

const CACHE_CAPACITY: usize = 4;

#[derive(Default)]
struct ValidationCache {
    entries: VecDeque<([u8; 32], ValidationResult)>,
}

static CACHE: OnceLock<Mutex<ValidationCache>> = OnceLock::new();

pub fn get_or_compute(
    source: &[u8],
    svg: &str,
    width: u32,
    height: u32,
    options: ValidationOptions,
) -> Result<ValidationResult, String> {
    let key = key(source, svg, width, height, options);
    let cache = CACHE.get_or_init(|| Mutex::new(ValidationCache::default()));
    if let Some(result) = cache
        .lock()
        .map_err(|_| "Validation cache is unavailable")?
        .entries
        .iter()
        .find(|(entry, _)| entry == &key)
        .map(|(_, result)| result.clone())
    {
        let mut result = result;
        result.cache_hit = true;
        return Ok(result);
    }

    let result = validate_uncached(source, svg, width, height, options)?;
    let mut guard = cache
        .lock()
        .map_err(|_| "Validation cache is unavailable")?;
    guard.entries.push_front((key, result.clone()));
    while guard.entries.len() > CACHE_CAPACITY {
        guard.entries.pop_back();
    }
    Ok(result)
}

fn key(source: &[u8], svg: &str, width: u32, height: u32, options: ValidationOptions) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(source);
    hash.update(svg.as_bytes());
    hash.update(width.to_le_bytes());
    hash.update(height.to_le_bytes());
    hash.update(options.weights.perceptual.to_le_bytes());
    hash.update(options.weights.alpha.to_le_bytes());
    hash.update(options.weights.edge.to_le_bytes());
    hash.update([u8::from(options.include_difference_maps)]);
    hash.finalize().into()
}
