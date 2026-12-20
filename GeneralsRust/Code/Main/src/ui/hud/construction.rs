//! Construction panel, build queue items, and placement preview state.

use super::*;

/// Residual bucket kept for force_tab / hide; GameHUD does not invent a cameo grid.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub(super) struct CommandSetCameo {
    tab: ConstructionTab,
    item_name: String,
    display_name: String,
    cost: i32,
    build_key: Option<KeyCode>,
}

/// Construction panel for building units and structures
pub struct ConstructionPanel {
    pub(super) position: (i32, i32),
    size: (u32, u32),
    pub(super) visible: bool,
    pub(super) current_tab: ConstructionTab,
    pub(crate) building_queue: Vec<BuildQueueItem>,
    pub(super) selected_building: Option<String>,
    /// Presentation command_set_override residual (empty = template default).
    command_set_override: String,
    tab_buttons: Vec<TabButton>,
    pub(super) construction_buttons: Vec<ConstructionButton>,
    pub(super) command_set_cameos: Vec<CommandSetCameo>,
    /// C++ structure placement cursor residual (template awaiting map click).
    pub(crate) pending_structure_placement: Option<String>,
    /// Ghost overlay residual while arming DozerConstruct.
    placement: crate::ui::construction_panel::PlacementPreview,
    /// Special-power / order radius cursor residual.
    radius_overlay: Option<crate::ui::construction_panel::RadiusCursorOverlay>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstructionTab {
    Buildings,
    Infantry,
    Vehicles,
    Aircraft,
    NavalUnits,
    SuperWeapons,
}

#[derive(Debug, Clone)]
pub struct BuildQueueItem {
    pub item_name: String,
    pub display_name: String,
    pub progress: f32,
    pub cost: i32,
    pub build_time: f32,
    pub remaining_time: f32,
    /// C++ `m_queueData[i].productionID`. Host aliases this as the displayed slot index.
    pub production_id: u32,
    pub queue_index: usize,
    pub position: (i32, i32),
    pub size: (u32, u32),
    /// C++ PRODUCTION_UPGRADE vs PRODUCTION_UNIT residual.
    pub is_upgrade: bool,
}

#[derive(Debug, Clone)]
struct TabButton {
    tab: ConstructionTab,
    position: (i32, i32),
    size: (u32, u32),
    hovered: bool,
    active: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ConstructionButton {
    pub(super) item_name: String,
    pub(super) display_name: String,
    pub(super) position: (i32, i32),
    pub(super) size: (u32, u32),
    pub(super) cost: i32,
    pub(super) enabled: bool,
    pub(super) hovered: bool,
    pub(super) build_key: Option<KeyCode>,
}

impl ConstructionPanel {
    /// Apply CanMake available residual onto construction buttons by item_name.
    pub fn apply_can_make_availability(
        &mut self,
        by_name: &std::collections::HashMap<String, bool>,
    ) {
        for btn in &mut self.construction_buttons {
            let key = btn.item_name.to_ascii_lowercase();
            if let Some(available) = by_name.get(&key) {
                btn.enabled = *available;
            }
        }
    }

    pub fn new(x: i32, y: i32) -> Self {
        Self {
            position: (x, y),
            size: (600, layout::HUD_PANEL_HEIGHT),
            visible: false,
            current_tab: ConstructionTab::Buildings,
            building_queue: Vec::new(),
            selected_building: None,
            command_set_override: String::new(),
            tab_buttons: Vec::new(),
            construction_buttons: Vec::new(),
            command_set_cameos: Vec::new(),
            pending_structure_placement: None,
            placement: crate::ui::construction_panel::PlacementPreview::default(),
            radius_overlay: None,
        }
    }

    pub fn is_structure_tab(&self) -> bool {
        matches!(self.current_tab, ConstructionTab::Buildings)
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn current_tab(&self) -> ConstructionTab {
        self.current_tab
    }

    /// Cycle/force construction tab residual without changing selected producer.
    pub fn force_tab(&mut self, tab: ConstructionTab) {
        self.current_tab = tab;
        self.relayout_command_set_cameos();
    }

    pub fn pending_structure_placement(&self) -> Option<&str> {
        self.pending_structure_placement.as_deref()
    }

    pub fn clear_structure_placement(&mut self) {
        self.pending_structure_placement = None;
        self.placement.cancel();
    }

    /// Finish placement while retaining the angle needed by the build command.
    pub fn finish_structure_placement(&mut self) -> f32 {
        let angle = self.placement.facing_radians;
        self.clear_structure_placement();
        angle
    }

    pub fn arm_structure_placement_with_facts(
        &mut self,
        template_name: String,
        facing_radians: f32,
        footprint_half_extents: (f32, f32),
    ) {
        self.pending_structure_placement = Some(template_name.clone());
        self.placement.start(
            &template_name,
            &template_name,
            0,
            facing_radians,
            footprint_half_extents,
        );
    }

    /// Update placement ghost world cursor + legality residual.
    pub fn sync_structure_placement_cursor(&mut self, world_x: f32, world_z: f32, is_legal: bool) {
        if self.pending_structure_placement.is_some() {
            self.placement.update_cursor(world_x, world_z, is_legal);
        }
    }

    pub fn placement_preview(&self) -> &crate::ui::construction_panel::PlacementPreview {
        &self.placement
    }

    pub fn set_structure_placement_facing(&mut self, angle_radians: f32) {
        self.placement.set_facing(angle_radians);
    }

    pub fn set_radius_overlay(
        &mut self,
        overlay: Option<crate::ui::construction_panel::RadiusCursorOverlay>,
    ) {
        self.radius_overlay = overlay;
    }

    pub fn radius_overlay(&self) -> Option<&crate::ui::construction_panel::RadiusCursorOverlay> {
        self.radius_overlay.as_ref()
    }

    pub fn clear_radius_overlay(&mut self) {
        self.radius_overlay = None;
    }

    pub fn sync_radius_overlay_cursor(&mut self, world_x: f32, world_z: f32) {
        if let Some(ov) = self.radius_overlay.as_mut() {
            ov.centre = (world_x, world_z);
        }
    }

    pub fn show_for_building(&mut self, building_name: &str) {
        self.show_for_building_with_command_set(building_name, None);
    }

    pub fn show_for_building_with_command_set(
        &mut self,
        building_name: &str,
        command_set_override: Option<&str>,
    ) {
        self.visible = true;
        self.selected_building = Some(building_name.to_string());
        self.command_set_override = command_set_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("")
            .to_string();
        self.setup_construction_options(building_name);
    }

    pub fn command_set_override(&self) -> &str {
        &self.command_set_override
    }

    pub fn hide(&mut self) {
        self.visible = false;
        self.selected_building = None;
        self.construction_buttons.clear();
        self.command_set_cameos.clear();
        self.pending_structure_placement = None;
    }

    fn setup_construction_options(&mut self, _building_name: &str) {
        // C++ ControlBar::populateCommand binds CommandSet slots 1-14 on the
        // command strip. GameHUD must not invent a second tabbed cameo grid.
        self.construction_buttons.clear();
        self.command_set_cameos.clear();
        self.tab_buttons.clear();
    }

    fn relayout_command_set_cameos(&mut self) {
        // C++ has no Buildings/Units tab strip and no second cameo grid.
        self.construction_buttons.clear();
    }

    pub fn add_to_queue(
        &mut self,
        item_name: &str,
        display_name: &str,
        cost: i32,
        build_time: f32,
    ) {
        let queue_index = self.building_queue.len();
        self.building_queue.push(BuildQueueItem {
            item_name: item_name.to_string(),
            display_name: display_name.to_string(),
            progress: 0.0,
            cost,
            build_time,
            remaining_time: build_time,
            production_id: queue_index as u32,
            queue_index,
            position: (0, 0),
            size: (0, 0),
            is_upgrade: false,
        });
        self.layout_queue_slots();
    }

    pub fn update_queue(&mut self, _delta_time: f32) -> Vec<String> {
        // C++ ControlBar never advances ProductionUpdate remaining time from
        // render dt. Completion is a logic event; no invented complete toast.
        Vec::new()
    }

    /// C++ ControlBar queue icons sit on the same command-button windows.
    /// Live HUD places filled slots on the construction panel for LMB cancel.
    pub(super) fn layout_queue_slots(&mut self) {
        let button_size = 48u32;
        let spacing = 4u32;
        let start_x = self.position.0 + 320;
        let start_y = self.position.1 + 40;
        for (i, item) in self.building_queue.iter_mut().enumerate() {
            item.queue_index = i;
            item.production_id = i as u32;
            item.position = (start_x + i as i32 * (button_size + spacing) as i32, start_y);
            item.size = (button_size, button_size);
        }
    }

    pub(super) fn clicked_queue_slot(&self, x: i32, y: i32) -> Option<usize> {
        self.building_queue.iter().position(|item| {
            item.size.0 > 0
                && item.size.1 > 0
                && utils::point_in_rect(
                    (x, y),
                    (item.position.0, item.position.1, item.size.0, item.size.1),
                )
        })
    }
}
