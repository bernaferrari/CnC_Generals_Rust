//! Live main-view dependencies. One logical step need not open a GPU pass.
//! Keep the tile pass shared until a draw actually needs another attachment.
use crate::rendering::frame_schedule::{FRAME_SCHEDULE, FramePhase, FrameSchedule, FrameWork};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SceneStep {
    /// Freeze the main queues. Dense indirect batches can defer their final
    /// visibility test until ground depth is available.
    PlanMeshes { ground_depth: bool },
    /// Terrain and then ground decals establish color and depth. A failure
    /// invalidates subsequent foundation work and the mesh flushes.
    Foundation(FramePhase),
    /// Consume the planned queues, write color/depth and produce sorted
    /// triangles. Clear here only when no foundation callback ran.
    Opaque { clear: bool },
    /// Load scene attachments. These callbacks still run on mesh failure.
    Layer(FramePhase),
    /// Consume the opaque flush's pending triangles against scene depth.
    Sorted,
    /// Resolve scene color before painting Overlay2D. Required even when
    /// there is no overlay work. Host filters and UI follow outside the scene.
    ResolveAndOverlay,
}

/// Derive the live plan from the fixed RTS3DScene::Flush order. The iterator
/// owns the queues so an abandoned frame cannot publish them to another one.
pub(crate) fn scene_steps(
    mut schedule: FrameSchedule,
) -> impl Iterator<Item = (SceneStep, Vec<FrameWork>)> {
    use SceneStep::*;
    let plan = PlanMeshes {
        ground_depth: schedule.has_ground(),
    };
    let mut clear = true;
    std::iter::once((plan, Vec::new())).chain(FRAME_SCHEDULE.into_iter().filter_map(move |phase| {
        let work = schedule.take(phase);
        let step = match phase {
            FramePhase::Opaque => Opaque { clear },
            FramePhase::Sorted => Sorted,
            FramePhase::Overlay2D => ResolveAndOverlay,
            _ if work.is_empty() => return None,
            FramePhase::Terrain | FramePhase::DecalShadows => {
                clear = false;
                Foundation(phase)
            }
            FramePhase::OccludedStencil
            | FramePhase::Trees
            | FramePhase::StencilShadows
            | FramePhase::StaticSort
            | FramePhase::Translucent
            | FramePhase::Particles => Layer(phase),
        };
        Some((step, work))
    }))
}

#[cfg(test)]
mod tests {
    use super::SceneStep::*;
    use super::*;
    use crate::rendering::frame_schedule::{FrameWork, ScopedNativePass};

    fn plan(schedule: FrameSchedule) -> Vec<SceneStep> {
        scene_steps(schedule).map(|(step, _)| step).collect()
    }

    #[test]
    fn empty_scene_still_clears_and_resolves() {
        assert_eq!(
            plan(FrameSchedule::default()),
            [
                PlanMeshes {
                    ground_depth: false
                },
                Opaque { clear: true },
                Sorted,
                ResolveAndOverlay,
            ]
        );
    }

    #[test]
    fn decals_inhibit_the_clear_without_promising_ground_depth() {
        let mut schedule = FrameSchedule::default();
        schedule.push(
            FramePhase::DecalShadows,
            FrameWork::ScopedNative(ScopedNativePass::ProjectedDecalShadows),
        );
        assert_eq!(
            plan(schedule),
            [
                PlanMeshes {
                    ground_depth: false
                },
                Foundation(FramePhase::DecalShadows),
                Opaque { clear: false },
                Sorted,
                ResolveAndOverlay,
            ]
        );
    }

    #[test]
    fn native_ground_supplies_depth_before_opaque_and_water_precedes_sorting() {
        let mut schedule = FrameSchedule::default();
        for (phase, pass) in [
            (FramePhase::Particles, ScopedNativePass::ClientEffects),
            (FramePhase::StaticSort, ScopedNativePass::TerrainWater),
            (FramePhase::Terrain, ScopedNativePass::TerrainGround),
        ] {
            schedule.push(phase, FrameWork::ScopedNative(pass));
        }
        assert_eq!(
            plan(schedule),
            [
                PlanMeshes { ground_depth: true },
                Foundation(FramePhase::Terrain),
                Opaque { clear: false },
                Layer(FramePhase::StaticSort),
                Sorted,
                Layer(FramePhase::Particles),
                ResolveAndOverlay,
            ]
        );
    }
}
