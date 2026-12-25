//! Actual native Client particle admission, without a GPU or global World.
use super::*;
use crate::effects::particle_manager::{
    GameClientRandomVariable, NativeParticleObjectLifecycle, ParticleSystemManager,
    ParticleSystemTemplate,
};
