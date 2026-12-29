//! Frozen ControlBar art from the receiving match's template catalog.

use super::PresentationFrame;
use game_engine::common::{
    fast_hash::{FxHashMap, FxHashSet},
    thing::receiving_module_content::ReceivingModuleContent,
};
use std::collections::HashMap;

impl PresentationFrame {
    pub(super) fn freeze_selection_art(&mut self, content: &ReceivingModuleContent) {
        let selected = (self.selected.len() > 1)
            .then(|| self.selected.iter().copied().collect::<FxHashSet<_>>());
        let listed = |id| match &selected {
            Some(ids) => ids.contains(&id),
            None => self.selected.first() == Some(&id),
        };
        let mut portraits = FxHashMap::default();
        let mut images = HashMap::new();

        for object in &self.objects {
            if !object.selected && !listed(object.id) {
                continue;
            }

            // ControlBarCommand.cpp:611 uses the produced template. A local
            // producer can expose queue art even when its portrait is hidden.
            let local = self.is_owned_by_local(object);
            if local {
                for item in &object.production.queue {
                    let name = &item.template_name;
                    if item.is_upgrade || images.contains_key(name) {
                        continue;
                    }
                    if let Some(template) = content.admitted_template(name)
                        && !template.button_image_name().is_empty()
                    {
                        images.insert(name.clone(), template.button_image_name().to_owned());
                    }
                }
            }

            if !object.eligible_for_selection_ui() {
                continue;
            }
            let Some(mut template) = content.admitted_template(&object.template_name) else {
                continue;
            };
            if template.show_portrait_when_controlled() && !local {
                continue;
            }
            // ControlBar.cpp:2571-2601 uses the apparent template for
            // enemy disguises and suppresses their private civilian art.
            if self.local_viewer_sees_enemy_disguise(object) {
                let Some(apparent) = object
                    .stealth
                    .disguise_as_template
                    .as_deref()
                    .and_then(|name| content.admitted_template(name))
                    .filter(|plan| !plan.show_portrait_when_controlled())
                else {
                    continue;
                };
                template = apparent;
            }
            portraits.insert(
                object.id,
                template.selected_portrait_name().map(str::to_owned),
            );
        }
        self.commands.selected_portraits = portraits;
        self.commands.selected_production_images = images;
    }
}

#[test]
fn selection_art_distinguishes_portrait_visibility_from_queue_ownership() {
    use super::{GameLogic, ObjectId, PresentationProductionItem, Team, Vec3};
    use crate::game_logic::ThingTemplate;

    let catalog = crate::assets::ReceivingObjectContent::from_sources([(
        "art.ini".into(),
        "Object Tank\nKindOf = VEHICLE\nSelectPortrait = Pilot\nButtonImage = BuildTank\nEnd\n\
         Object Jeep\nKindOf = VEHICLE\nSelectPortrait = Driver\nButtonImage = BuildJeep\nEnd"
            .into(),
    )])
    .unwrap();
    let mut logic = GameLogic::new();
    let mut tank = ThingTemplate::new("Tank");
    tank.set_health(100.0);
    logic.definitions.templates.insert("Tank".into(), tank);
    let id = logic.create_object("Tank", Team::USA, Vec3::ZERO).unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let order = |name: &str| PresentationProductionItem {
        template_name: name.into(),
        runtime_entry_identity: 0,
        progress: 0.,
        total_time: 1.,
        progress_ratio: 0.,
        cost_supplies: 0,
        is_upgrade: false,
    };
    let mut enemy = frame.objects[0].clone();
    enemy.id = ObjectId(id.0 + 1);
    enemy.owner_player_id = Some(1);
    enemy.selected = true;
    enemy.production.queue = vec![order("Jeep")];
    let mut local = frame.objects[0].clone();
    local.owner_player_id = Some(0);
    local.selected = false;
    local.selection.unselectable = true;
    local.production.queue = vec![order("Tank"), order("Tank")];
    frame.selected = vec![id];
    frame.objects = vec![local, enemy.clone()].into();
    frame.freeze_selection_art(catalog.module_content());
    assert_eq!(frame.commands.selected_production_images.len(), 1);
    assert_eq!(
        frame.commands.selected_production_images["Tank"],
        "BuildTank"
    );
    assert!(!frame.commands.selected_portraits.contains_key(&id));
    assert_eq!(
        frame.commands.selected_portraits[&enemy.id].as_deref(),
        Some("Pilot")
    );

    // Imported rosters may repeat an ID. The last eligible portrait wins.
    frame.selected.push(enemy.id);
    enemy.template_name = "Jeep".into();
    frame.objects.push(enemy.clone());
    frame.freeze_selection_art(catalog.module_content());
    assert_eq!(
        frame.commands.selected_portraits[&enemy.id].as_deref(),
        Some("Driver")
    );
}
