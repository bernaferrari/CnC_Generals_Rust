//! Host DamDie residual (enable water waveguides when dam dies).
//!
//! C++: `DamDie::onDie` walks all objects; for each KINDOF_WAVEGUIDE clears
//! DISABLED_DEFAULT so flood wave objects start moving.
//!
//! Residual playability slice:
//! - Dam template death enables WAVEGUIDE-kind objects (clear disabled_default)
//! - WaveGuide objects begin as disabled until dam dies
//!
//! Fail-closed: not full WaveGuideUpdate hydrodynamics / terrain flood mesh.

use serde::{Deserialize, Serialize};

/// C++ DISABLED_DEFAULT residual bit (DamDie / WaveGuide startup).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HostDamDieState {
    /// True once dam onDie residual has fired.
    pub dam_died: bool,
}


/// Template / kind peel for waveguide objects.
pub fn is_wave_guide_template(name: &str) -> bool {
    // All three accepted tokens contain "wave"; skip the allocation otherwise.
    if !name.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"wave")) {
        return false;
    }
    let n = name.to_ascii_lowercase();
    n.contains("waveguide") || n.contains("waterwave") || n.contains("floodwave")
}

#[cfg(test)]
mod tests {
    use super::*;


    #[test]
    fn waveguide_name_match() {
        assert!(is_wave_guide_template("WaveGuide1"));
        assert!(is_wave_guide_template("WaterWaveA"));
        assert!(!is_wave_guide_template("AmericaJetRaptor"));
    }
}
