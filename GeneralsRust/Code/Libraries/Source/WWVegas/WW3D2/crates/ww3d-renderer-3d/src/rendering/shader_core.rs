//! Shader core - shader management

#[derive(Debug, Clone)]
pub struct ShaderClass {
    // Stub implementation
}

impl ShaderClass {
    pub fn new() -> Self {
        Self {}
    }

    pub fn guess_sort_level(&self) -> u32 {
        0
    }
}

impl Default for ShaderClass {
    fn default() -> Self {
        Self::new()
    }
}
