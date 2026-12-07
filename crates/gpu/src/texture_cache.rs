//! Bounded LRU cache for decoded RGBA8 cover artwork textures.
//!
//! Enforces both a strict total byte cap (default 32 MiB) and a per-image upper
//! bound (default 4 MiB and 1024x1024 pixels) to prevent untrusted or oversized
//! album artwork from exhausting host or GPU memory.

use std::collections::{BTreeMap, HashMap};

use thiserror::Error;

/// Default maximum total memory budget for cached decoded RGBA8 textures (32 MiB).
pub const DEFAULT_MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;

/// Default maximum byte size for a single cached RGBA8 texture (4 MiB).
pub const DEFAULT_MAX_ENTRY_BYTES: usize = 4 * 1024 * 1024;

/// Default maximum width or height in pixels for a single cached texture (1024 px).
pub const DEFAULT_MAX_DIMENSION: u32 = 1024;

/// Errors returned when validating or inserting a texture into [`TextureCache`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TextureCacheError {
    /// The provided cache key was empty.
    #[error("texture cache key must not be empty")]
    EmptyKey,
    /// Width or height was zero (or overflowed pixel byte calculation).
    #[error("invalid texture dimensions {width}x{height}")]
    InvalidDimensions {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
    },
    /// Either width or height exceeded the configured dimension limit.
    #[error("texture dimensions {width}x{height} exceed maximum allowed {max_dimension}x{max_dimension}")]
    DimensionLimitExceeded {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// Configured maximum dimension in pixels.
        max_dimension: u32,
    },
    /// The RGBA8 buffer length did not equal `width * height * 4`.
    #[error("RGBA8 buffer length {actual} does not match expected {expected} bytes")]
    ByteLengthMismatch {
        /// Expected RGBA8 byte length (`width * height * 4`).
        expected: usize,
        /// Actual buffer length provided.
        actual: usize,
    },
    /// Single image exceeded the maximum per-entry byte limit.
    #[error("texture size {bytes} bytes exceeds single-entry limit of {max_entry_bytes} bytes")]
    EntryTooLarge {
        /// Size of the rejected texture in bytes.
        bytes: usize,
        /// Maximum allowed bytes per single entry.
        max_entry_bytes: usize,
    },
    /// Single image exceeded the total cache capacity.
    #[error("texture size {bytes} bytes exceeds total cache capacity of {max_cache_bytes} bytes")]
    ExceedsCacheCapacity {
        /// Size of the rejected texture in bytes.
        bytes: usize,
        /// Configured total cache capacity in bytes.
        max_cache_bytes: usize,
    },
}

/// Decoded RGBA8 artwork entry stored inside [`TextureCache`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedTexture {
    /// Cache key (for example, provider + account + artwork hash or URI).
    pub key: String,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Tightly packed RGBA8 pixel data (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

impl CachedTexture {
    /// Returns the size of the decoded RGBA8 pixel buffer in bytes.
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }
}

#[derive(Clone, Debug)]
struct CacheEntry {
    texture: CachedTexture,
    last_used_seq: u64,
}

/// Strictly bounded LRU cache for decoded RGBA8 artwork textures.
#[derive(Debug)]
pub struct TextureCache {
    max_bytes: usize,
    max_entry_bytes: usize,
    max_dimension: u32,
    current_bytes: usize,
    access_counter: u64,
    eviction_count: u64,
    entries: HashMap<String, CacheEntry>,
    lru_order: BTreeMap<u64, String>,
}

impl Default for TextureCache {
    fn default() -> Self {
        Self::with_limits(
            DEFAULT_MAX_CACHE_BYTES,
            DEFAULT_MAX_ENTRY_BYTES,
            DEFAULT_MAX_DIMENSION,
        )
    }
}

impl TextureCache {
    /// Creates a new [`TextureCache`] with the given total byte cap and default
    /// per-entry limits (4 MiB, 1024x1024).
    pub fn new(max_bytes: usize) -> Self {
        Self::with_limits(max_bytes, DEFAULT_MAX_ENTRY_BYTES, DEFAULT_MAX_DIMENSION)
    }

    /// Creates a new [`TextureCache`] with explicit total capacity, single-entry
    /// byte cap, and single-image dimension limit.
    pub fn with_limits(max_bytes: usize, max_entry_bytes: usize, max_dimension: u32) -> Self {
        Self {
            max_bytes,
            max_entry_bytes,
            max_dimension,
            current_bytes: 0,
            access_counter: 0,
            eviction_count: 0,
            entries: HashMap::new(),
            lru_order: BTreeMap::new(),
        }
    }

    /// Inserts or replaces a decoded RGBA8 texture in the cache.
    ///
    /// Validates key, dimensions, RGBA8 buffer length, single-entry byte cap,
    /// and total cache capacity before mutating cache state. If the cache would
    /// exceed `max_bytes`, least-recently-used entries are evicted until the
    /// new entry fits.
    pub fn insert(
        &mut self,
        key: impl Into<String>,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<(), TextureCacheError> {
        let key = key.into();
        if key.is_empty() {
            return Err(TextureCacheError::EmptyKey);
        }
        if width == 0 || height == 0 {
            return Err(TextureCacheError::InvalidDimensions { width, height });
        }
        if width > self.max_dimension || height > self.max_dimension {
            return Err(TextureCacheError::DimensionLimitExceeded {
                width,
                height,
                max_dimension: self.max_dimension,
            });
        }

        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(TextureCacheError::InvalidDimensions { width, height })?;

        let actual = rgba.len();
        if actual != expected {
            return Err(TextureCacheError::ByteLengthMismatch { expected, actual });
        }
        if actual > self.max_entry_bytes {
            return Err(TextureCacheError::EntryTooLarge {
                bytes: actual,
                max_entry_bytes: self.max_entry_bytes,
            });
        }
        if actual > self.max_bytes {
            return Err(TextureCacheError::ExceedsCacheCapacity {
                bytes: actual,
                max_cache_bytes: self.max_bytes,
            });
        }

        // Remove existing entry for the same key first so replacement accounting is exact.
        if self.entries.contains_key(&key) {
            let _ = self.remove(&key);
        }

        while self.current_bytes.saturating_add(actual) > self.max_bytes {
            if self.evict_lru().is_none() {
                break;
            }
        }

        self.access_counter += 1;
        let seq = self.access_counter;
        self.lru_order.insert(seq, key.clone());
        self.entries.insert(
            key.clone(),
            CacheEntry {
                texture: CachedTexture {
                    key,
                    width,
                    height,
                    rgba,
                },
                last_used_seq: seq,
            },
        );
        self.current_bytes += actual;
        Ok(())
    }

    /// Retrieves a cached texture by key and marks it as most-recently used.
    pub fn get(&mut self, key: &str) -> Option<&CachedTexture> {
        let entry = self.entries.get_mut(key)?;
        self.access_counter += 1;
        let seq = self.access_counter;
        self.lru_order.remove(&entry.last_used_seq);
        entry.last_used_seq = seq;
        self.lru_order.insert(seq, entry.texture.key.clone());
        Some(&entry.texture)
    }

    /// Retrieves a cached texture without altering LRU recency order.
    pub fn peek(&self, key: &str) -> Option<&CachedTexture> {
        self.entries.get(key).map(|entry| &entry.texture)
    }

    /// Returns `true` if `key` is currently resident in the cache.
    pub fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    /// Removes a specific entry from the cache, returning it if present.
    pub fn remove(&mut self, key: &str) -> Option<CachedTexture> {
        let removed = self.entries.remove(key)?;
        self.lru_order.remove(&removed.last_used_seq);
        self.current_bytes = self
            .current_bytes
            .saturating_sub(removed.texture.rgba.len());
        Some(removed.texture)
    }

    /// Clears all entries from the cache and resets byte consumption to zero.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
        self.current_bytes = 0;
    }

    /// Updates the maximum total cache byte cap and evicts LRU entries as needed.
    pub fn set_max_bytes(&mut self, new_max_bytes: usize) {
        self.max_bytes = new_max_bytes;
        while self.current_bytes > self.max_bytes {
            if self.evict_lru().is_none() {
                break;
            }
        }
    }

    /// Number of cached texture entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no textures are cached.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Current total decoded RGBA8 bytes stored in the cache.
    pub fn current_bytes(&self) -> usize {
        self.current_bytes
    }

    /// Configured maximum total bytes allowed in the cache.
    pub fn max_bytes(&self) -> usize {
        self.max_bytes
    }

    /// Configured maximum bytes allowed for any single texture entry.
    pub fn max_entry_bytes(&self) -> usize {
        self.max_entry_bytes
    }

    /// Configured maximum width/height in pixels for any single texture entry.
    pub fn max_dimension(&self) -> u32 {
        self.max_dimension
    }

    /// Cumulative number of entries evicted due to capacity pressure.
    pub fn eviction_count(&self) -> u64 {
        self.eviction_count
    }

    fn evict_lru(&mut self) -> Option<CachedTexture> {
        let (_, key) = self.lru_order.pop_first()?;
        let removed = self.entries.remove(&key)?;
        self.current_bytes = self
            .current_bytes
            .saturating_sub(removed.texture.rgba.len());
        self.eviction_count += 1;
        tracing::trace!(
            key = %removed.texture.key,
            freed_bytes = removed.texture.rgba.len(),
            remaining_bytes = self.current_bytes,
            "evicted LRU artwork texture"
        );
        Some(removed.texture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba_buffer(width: u32, height: u32, fill: u8) -> Vec<u8> {
        vec![fill; (width as usize) * (height as usize) * 4]
    }

    #[test]
    fn default_limits_match_spec() {
        let cache = TextureCache::default();
        assert_eq!(cache.max_bytes(), 32 * 1024 * 1024);
        assert_eq!(cache.max_entry_bytes(), 4 * 1024 * 1024);
        assert_eq!(cache.max_dimension(), 1024);
        assert!(cache.is_empty());
        assert_eq!(cache.current_bytes(), 0);
    }

    #[test]
    fn lru_eviction_respects_recency_and_byte_cap() {
        // Each 16x16 RGBA8 image = 1024 bytes. Cap at 2048 bytes (2 images).
        let mut cache = TextureCache::new(2048);

        cache.insert("a", 16, 16, rgba_buffer(16, 16, 1)).unwrap();
        cache.insert("b", 16, 16, rgba_buffer(16, 16, 2)).unwrap();
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.current_bytes(), 2048);

        // Touch "a" so "b" becomes the least-recently-used entry.
        let a = cache.get("a").expect("a should be cached");
        assert_eq!(a.rgba[0], 1);

        // Inserting "c" must evict "b", keeping "a" and "c".
        cache.insert("c", 16, 16, rgba_buffer(16, 16, 3)).unwrap();
        assert!(!cache.contains("b"));
        assert!(cache.contains("a"));
        assert!(cache.contains("c"));
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.current_bytes(), 2048);
        assert_eq!(cache.eviction_count(), 1);
    }

    #[test]
    fn rejects_oversized_dimensions_and_single_entry_bytes_without_evicting_existing() {
        let mut cache = TextureCache::default();
        cache.insert("valid", 8, 8, rgba_buffer(8, 8, 9)).unwrap();

        // > 1024x1024 must be rejected even if byte count is small (e.g. 1025x1).
        let err = cache
            .insert("too_wide", 1025, 1, rgba_buffer(1025, 1, 0))
            .unwrap_err();
        assert_eq!(
            err,
            TextureCacheError::DimensionLimitExceeded {
                width: 1025,
                height: 1,
                max_dimension: 1024,
            }
        );

        let err = cache
            .insert("too_tall", 1, 1025, rgba_buffer(1, 1025, 0))
            .unwrap_err();
        assert_eq!(
            err,
            TextureCacheError::DimensionLimitExceeded {
                width: 1,
                height: 1025,
                max_dimension: 1024,
            }
        );

        // Custom cache with smaller single-entry limit (e.g. 4 MiB default; test 1024 bytes cap).
        let mut strict = TextureCache::with_limits(8192, 1024, 1024);
        strict.insert("ok", 16, 16, rgba_buffer(16, 16, 5)).unwrap();
        let err = strict
            .insert("too_big_bytes", 32, 32, rgba_buffer(32, 32, 6))
            .unwrap_err();
        assert_eq!(
            err,
            TextureCacheError::EntryTooLarge {
                bytes: 4096,
                max_entry_bytes: 1024,
            }
        );

        // Existing valid entries were untouched by rejected inserts.
        assert!(cache.contains("valid"));
        assert_eq!(cache.len(), 1);
        assert!(strict.contains("ok"));
        assert_eq!(strict.len(), 1);
    }

    #[test]
    fn max_allowed_1024x1024_4mib_image_is_accepted() {
        let mut cache = TextureCache::default();
        let bytes = rgba_buffer(1024, 1024, 42);
        assert_eq!(bytes.len(), 4 * 1024 * 1024);
        cache.insert("max_cover", 1024, 1024, bytes).unwrap();
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.current_bytes(), 4 * 1024 * 1024);
    }

    #[test]
    fn rejects_invalid_inputs_and_handles_replacement_and_resize() {
        let mut cache = TextureCache::new(4096);

        assert_eq!(
            cache.insert("", 2, 2, rgba_buffer(2, 2, 0)),
            Err(TextureCacheError::EmptyKey)
        );
        assert_eq!(
            cache.insert("zero", 0, 10, Vec::new()),
            Err(TextureCacheError::InvalidDimensions {
                width: 0,
                height: 10
            })
        );
        assert_eq!(
            cache.insert("mismatch", 4, 4, vec![0; 10]),
            Err(TextureCacheError::ByteLengthMismatch {
                expected: 64,
                actual: 10
            })
        );
        assert_eq!(
            cache.insert("exceeds_cap", 64, 64, rgba_buffer(64, 64, 0)),
            Err(TextureCacheError::ExceedsCacheCapacity {
                bytes: 16384,
                max_cache_bytes: 4096,
            })
        );

        // Replacement updates byte accounting cleanly.
        cache.insert("k1", 16, 16, rgba_buffer(16, 16, 1)).unwrap(); // 1024 B
        cache.insert("k2", 16, 16, rgba_buffer(16, 16, 2)).unwrap(); // 1024 B
        assert_eq!(cache.current_bytes(), 2048);

        cache.insert("k1", 32, 16, rgba_buffer(32, 16, 3)).unwrap(); // 2048 B
        assert_eq!(cache.current_bytes(), 3072);
        assert_eq!(cache.peek("k1").unwrap().width, 32);

        // Shrinking max_bytes evicts LRU ("k2") first.
        cache.set_max_bytes(2048);
        assert!(!cache.contains("k2"));
        assert!(cache.contains("k1"));
        assert_eq!(cache.current_bytes(), 2048);

        cache.clear();
        assert!(cache.is_empty());
        assert_eq!(cache.current_bytes(), 0);
    }
}
