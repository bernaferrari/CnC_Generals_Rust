//! Small geometry and path-resolution helpers shared by terrain behavior modules.

use super::*;

pub(super) fn path_with_map_variants(input: &Path) -> Vec<PathBuf> {
    let mut variants = vec![input.to_path_buf()];
    if input.extension().is_none() {
        variants.push(input.with_extension("map"));
        variants.push(input.with_extension("MAP"));
    }
    variants
}
