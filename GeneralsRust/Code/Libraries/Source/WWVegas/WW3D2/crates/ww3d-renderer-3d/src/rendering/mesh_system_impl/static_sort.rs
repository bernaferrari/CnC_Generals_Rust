#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;
use crate::lock_or_recover;
use std::sync::Arc;

/// Static sort list for transparent object sorting
#[derive(Debug, Default)]
pub(crate) struct StaticSortState {
    entries: Vec<Arc<StaticSortRenderObject>>,
    meshes: Vec<Option<Arc<MeshClass>>>,
    sort_levels: Vec<u32>,
    enabled: bool,
    decals_enabled: bool,
    sorting_enabled: bool,
    flush_depth: u32,
}

pub(crate) fn default_static_sort_state() -> StaticSortState {
    StaticSortState {
        entries: Vec::new(),
        meshes: Vec::new(),
        sort_levels: Vec::new(),
        enabled: true,
        decals_enabled: true,
        sorting_enabled: true,
        flush_depth: 0,
    }
}

pub(super) fn with_sort_state<R>(
    r3d: &crate::process_state::Renderer3dState,
    f: impl FnOnce(&mut StaticSortState) -> R,
) -> R {
    f(&mut lock_or_recover(&r3d.static_sort_state))
}

#[derive(Clone)]
pub struct StaticSortEntry {
    handle: Arc<StaticSortRenderObject>,
    mesh: Option<Arc<MeshClass>>,
}

impl StaticSortEntry {
    fn from_handle(handle: Arc<StaticSortRenderObject>, mesh: Option<Arc<MeshClass>>) -> Self {
        Self { handle, mesh }
    }

    pub fn mesh_arc(&self) -> Option<Arc<MeshClass>> {
        self.mesh.clone()
    }

    pub fn render_object(&self) -> Arc<dyn RenderObjClass> {
        self.handle.render_obj()
    }
}

pub struct StaticSortFlushGuard {
    r3d: Arc<crate::process_state::Renderer3dState>,
}

impl Drop for StaticSortFlushGuard {
    fn drop(&mut self) {
        with_sort_state(&self.r3d, |state| {
            if state.flush_depth > 0 {
                state.flush_depth -= 1;
                if state.flush_depth == 0 {
                    state.entries.clear();
                    state.meshes.clear();
                    state.sort_levels.clear();
                }
            }
        });
    }
}

pub struct StaticSortManager;

impl StaticSortManager {
    pub fn set_static_sort_lists_enabled(r3d: &crate::process_state::Renderer3dState, enabled: bool) {
        with_sort_state(r3d, |state| {
            state.enabled = enabled;
            if !enabled {
                state.entries.clear();
                state.meshes.clear();
                state.sort_levels.clear();
            }
        });
    }

    pub fn set_decals_enabled(r3d: &crate::process_state::Renderer3dState, enabled: bool) {
        with_sort_state(r3d, |state| state.decals_enabled = enabled);
    }

    pub fn set_sorting_enabled(r3d: &crate::process_state::Renderer3dState, enabled: bool) {
        with_sort_state(r3d, |state| state.sorting_enabled = enabled);
    }

    pub fn are_static_sort_lists_enabled(r3d: &crate::process_state::Renderer3dState) -> bool {
        with_sort_state(r3d, |state| state.enabled && state.flush_depth == 0)
    }

    pub fn are_decals_enabled(r3d: &crate::process_state::Renderer3dState) -> bool {
        with_sort_state(r3d, |state| state.decals_enabled)
    }

    pub fn is_sorting_enabled(r3d: &crate::process_state::Renderer3dState) -> bool {
        with_sort_state(r3d, |state| state.sorting_enabled)
    }

    /// Admit the original mesh handle to the receiving renderer, never a cloned mesh.
    /// C++ mesh.cpp:579-592; ww3d.cpp:1906-1913 disables admission during flush.
    pub fn try_add_mesh(
        r3d: &crate::process_state::Renderer3dState,
        mesh: &Arc<MeshClass>,
    ) -> bool {
        let sort_level = mesh.get_sort_level();
        if sort_level == SORT_LEVEL_NONE {
            return false;
        }
        with_sort_state(r3d, |state| {
            if !state.enabled || state.flush_depth != 0 {
                return false;
            }
            state.entries.push(StaticSortRenderObject::from_arc(Arc::clone(mesh)));
            state.meshes.push(Some(Arc::clone(mesh)));
            state.sort_levels.push(sort_level);
            true
        })
    }

    pub fn add_to_static_sort_list(r3d: &crate::process_state::Renderer3dState, handle: Arc<StaticSortRenderObject>, sort_level: u32) {
        Self::add_to_static_sort_list_with_mesh(r3d, handle, sort_level, None);
    }

    pub fn add_to_static_sort_list_with_mesh(
        r3d: &crate::process_state::Renderer3dState,
        handle: Arc<StaticSortRenderObject>,
        sort_level: u32,
        mesh: Option<Arc<MeshClass>>,
    ) {
        with_sort_state(r3d, |state| {
            if !state.enabled || state.flush_depth != 0 {
                return;
            }
            state.entries.push(handle);
            state.meshes.push(mesh);
            state.sort_levels.push(sort_level);
        });
    }

    pub fn snapshot_static_sort_list(r3d: &crate::process_state::Renderer3dState) -> Option<(Vec<StaticSortEntry>, Vec<u32>)> {
        with_sort_state(r3d, |state| {
            if state.entries.is_empty() {
                return None;
            }
            let entries = state
                .entries
                .iter()
                .cloned()
                .zip(state.meshes.iter().cloned())
                .map(|(handle, mesh)| StaticSortEntry::from_handle(handle, mesh))
                .collect::<Vec<_>>();
            Some((entries, state.sort_levels.clone()))
        })
    }

    /// Consume pending entries once; a second flush cannot replay their admission.
    pub fn take_static_sort_list(
        r3d: &crate::process_state::Renderer3dState,
    ) -> Vec<(StaticSortEntry, u32)> {
        with_sort_state(r3d, |state| {
            state.entries.drain(..)
                .zip(state.meshes.drain(..))
                .zip(state.sort_levels.drain(..))
                .map(|((handle, mesh), level)| (StaticSortEntry::from_handle(handle, mesh), level))
                .collect()
        })
    }

    pub fn begin_flush(r3d: Arc<crate::process_state::Renderer3dState>) -> StaticSortFlushGuard {
        with_sort_state(&r3d, |state| state.flush_depth = state.flush_depth.saturating_add(1));
        StaticSortFlushGuard { r3d }
    }

    pub fn flush_static_sort_list(r3d: &crate::process_state::Renderer3dState) {
        with_sort_state(r3d, |state| {
            state.entries.clear();
            state.meshes.clear();
            state.sort_levels.clear();
        });
    }
}

