//! Fixed, enum-ordered frame schedule (renderer plan R3/R4).
//!
//! A frame records its work phase by phase in [`FRAME_SCHEDULE`] order; within
//! one phase, work records in submission order. Phases mirror C++
//! `RTS3DScene::Flush` (W3DScene.cpp) plus W3DDisplay's 2D pass, so draw order
//! is decided here, not by the order in which subsystems happened to queue.

use crate::core::error::RendererResult;

/// One stage of the frame. Variant order is the C++ stage order; the
/// recording order is [`FRAME_SCHEDULE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FramePhase {
    /// Height map, roads, bibs (`RTS3DScene` terrain render). Clears the frame.
    Terrain,
    /// `DoShadows(false)`: projected/decal shadows and ground decals such as
    /// selection circles and order lines, under every object.
    DecalShadows,
    /// `DX8MeshRendererClass::Flush`: opaque and non-sorting blended meshes.
    /// Recorded by the renderer itself.
    Opaque,
    /// `flushOccludedObjectsIntoStencil`: occluded player-color silhouettes.
    OccludedStencil,
    /// `DoTrees`: the shared projected tree decal immediately before tree geometry.
    Trees,
    /// `DoShadows(true)`: stencil volume shadows.
    StencilShadows,
    /// `Render_And_Clear_Static_Sort_Lists`: water.
    StaticSort,
    /// `flushTranslucentObjects`: translucent scene objects (laser lines).
    Translucent,
    /// `SortingRendererClass::Flush`: per-pass sorted translucent meshes.
    /// Recorded by the renderer itself.
    Sorted,
    /// `DoParticles`: particles, client decals, heat haze.
    Particles,
    /// W3DInGameUI 2D world overlays drawn before the window repaint
    /// (drag rectangle, health bars).
    Overlay2D,
}

impl FramePhase {
    /// Number of phases.
    pub const COUNT: usize = 11;

    /// Dense slot index for per-phase storage.
    pub const fn slot(self) -> usize {
        match self {
            Self::Terrain => 0,
            Self::DecalShadows => 1,
            Self::Opaque => 2,
            Self::OccludedStencil => 3,
            Self::Trees => 4,
            Self::StencilShadows => 5,
            Self::StaticSort => 6,
            Self::Translucent => 7,
            Self::Sorted => 8,
            Self::Particles => 9,
            Self::Overlay2D => 10,
        }
    }

    /// Phases recorded by the renderer itself rather than by queued work.
    pub const fn is_builtin(self) -> bool {
        matches!(self, Self::Opaque | Self::Sorted)
    }
}

/// Recording order of one frame: the C++ `RTS3DScene::Flush` order
/// (W3DScene.cpp: DoShadows(false), DX8MeshRenderer.Flush, occluded objects
/// into stencil, DoTrees, DoShadows(true), Render_And_Clear_Static_Sort_Lists,
/// flushTranslucentObjects, DoParticles + SortingRendererClass::Flush), then
/// W3DInGameUI's 2D world overlays.
pub const FRAME_SCHEDULE: [FramePhase; FramePhase::COUNT] = [
    FramePhase::Terrain,
    FramePhase::DecalShadows,
    FramePhase::Opaque,
    FramePhase::OccludedStencil,
    FramePhase::Trees,
    FramePhase::StencilShadows,
    FramePhase::StaticSort,
    FramePhase::Translucent,
    FramePhase::Sorted,
    FramePhase::Particles,
    FramePhase::Overlay2D,
];

/// A native scene pass whose owner (Main's frame receiver) is borrowed only
/// while this frame executes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopedNativePass {
    TerrainGround,
    TerrainTrees,
    ProjectedDecalShadows,
    TerrainWater,
    ClientEffects,
}

pub(crate) type OwnedFrameWork =
    Box<dyn FnOnce(&mut ww3d_engine::RenderFrame) -> RendererResult<()>>;

pub(crate) enum FrameWork {
    Owned(OwnedFrameWork),
    ScopedNative(ScopedNativePass),
}

/// Work queued for the next frame, bucketed by phase.
#[derive(Default)]
pub(crate) struct FrameSchedule {
    slots: [Vec<FrameWork>; FramePhase::COUNT],
}

impl FrameSchedule {
    pub(crate) fn push(&mut self, phase: FramePhase, work: FrameWork) {
        debug_assert!(!phase.is_builtin(), "{phase:?} is recorded by the renderer");
        self.slots[phase.slot()].push(work);
    }

    pub(crate) fn take(&mut self, phase: FramePhase) -> Vec<FrameWork> {
        std::mem::take(&mut self.slots[phase.slot()])
    }

    pub(crate) fn has_ground(&self) -> bool {
        self.slots[FramePhase::Terrain.slot()].iter().any(|work|
            matches!(work, FrameWork::ScopedNative(ScopedNativePass::TerrainGround)))
    }

    pub(crate) fn queued(&self, phase: FramePhase) -> usize {
        self.slots[phase.slot()].len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.slots.iter().all(Vec::is_empty)
    }

    pub(crate) fn clear(&mut self) {
        self.slots.iter_mut().for_each(Vec::clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_lists_every_phase_once() {
        let mut slots: Vec<usize> = FRAME_SCHEDULE.iter().map(|phase| phase.slot()).collect();
        slots.sort_unstable();
        assert_eq!(slots, (0..FramePhase::COUNT).collect::<Vec<_>>());
    }

    #[test]
    fn schedule_follows_rts3dscene_flush_order() {
        // FramePhase variants are declared in C++ stage order.
        let mut sorted = FRAME_SCHEDULE;
        sorted.sort_unstable();
        assert_eq!(sorted, FRAME_SCHEDULE);
    }
}
