//! C++ cache capacity changes affect later admission without pruning at setter time.

use std::path::Path;
use std::sync::Arc;

use super::AudioFileCache;

fn insert(cache: &AudioFileCache, key: &str, bytes: Vec<u8>) -> Option<Arc<Vec<u8>>> {
    cache.get_or_insert_named(key, || Some(bytes))
}
