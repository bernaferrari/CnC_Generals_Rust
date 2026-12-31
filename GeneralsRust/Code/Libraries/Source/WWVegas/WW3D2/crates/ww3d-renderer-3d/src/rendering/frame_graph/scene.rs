//! Live main-view dependencies. One logical step need not open a GPU pass.
//! Keep the tile pass shared until a draw actually needs another attachment.
use crate::rendering::frame_schedule::{
    FRAME_SCHEDULE, FramePhase, FrameSchedule, FrameWork, ScopedNativePass,
};

/// RTS3DScene::Flush (W3DScene.cpp:809–846) fixes where each borrowed
/// receiver runs. FRAME_SCHEDULE orders those phases. Only the native
/// ground marker in Terrain can supply depth to the indirect mesh plan.
pub(crate) fn native_phase(pass: ScopedNativePass) -> FramePhase {
    match pass {
        ScopedNativePass::TerrainGround => FramePhase::Terrain,
        ScopedNativePass::ProjectedDecalShadows => FramePhase::DecalShadows,
        ScopedNativePass::TerrainTrees => FramePhase::Trees,
        ScopedNativePass::TerrainWater => FramePhase::StaticSort,
        ScopedNativePass::ClientEffects => FramePhase::Particles,
    }
}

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
        let pass = ScopedNativePass::ProjectedDecalShadows;
        schedule.push(native_phase(pass), FrameWork::ScopedNative(pass));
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
        for pass in [
            ScopedNativePass::ClientEffects,
            ScopedNativePass::TerrainWater,
            ScopedNativePass::TerrainTrees,
            ScopedNativePass::ProjectedDecalShadows,
            ScopedNativePass::TerrainGround,
        ] {
            schedule.push(native_phase(pass), FrameWork::ScopedNative(pass));
        }
        assert_eq!(
            plan(schedule),
            [
                PlanMeshes { ground_depth: true },
                Foundation(FramePhase::Terrain),
                Foundation(FramePhase::DecalShadows),
                Opaque { clear: false },
                Layer(FramePhase::Trees),
                Layer(FramePhase::StaticSort),
                Sorted,
                Layer(FramePhase::Particles),
                ResolveAndOverlay,
            ]
        );
    }

    #[test]
    fn abandoning_a_plan_releases_its_callbacks_and_next_scene_uses_raster_clear() {
        let mut schedule = FrameSchedule::default();
        let pass = ScopedNativePass::TerrainGround;
        schedule.push(native_phase(pass), FrameWork::ScopedNative(pass));
        let token = std::rc::Rc::new(());
        let owner = std::rc::Rc::downgrade(&token);
        schedule.push(
            FramePhase::Overlay2D,
            FrameWork::Owned(Box::new(move |_| {
                drop(token);
                panic!("abandoned overlay ran")
            })),
        );
        let mut steps = scene_steps(std::mem::take(&mut schedule));
        assert_eq!(steps.next().unwrap().0, PlanMeshes { ground_depth: true });
        assert!(owner.upgrade().is_some());
        drop(steps);
        assert!(owner.upgrade().is_none());
        assert_eq!(
            plan(schedule),
            [
                PlanMeshes { ground_depth: false },
                Opaque { clear: true },
                Sorted,
                ResolveAndOverlay,
            ]
        );
    }
}
