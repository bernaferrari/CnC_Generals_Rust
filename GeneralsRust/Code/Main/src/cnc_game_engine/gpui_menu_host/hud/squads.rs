//! Narrowing the selection from its portraits.
use super::*;
use crate::game_logic::ObjectId;
use crate::presentation_frame::{PresentationFrame, RenderableObject};

fn owned(frame: &PresentationFrame, id: ObjectId) -> Option<&RenderableObject> {
    let unit = &frame.objects[frame.objects.binary_search_by_key(&id.0, |u| u.id.0).ok()?];
    (!unit.destroyed && !unit.construction.sold && unit.health_current > 0. && frame.is_owned_by_local(unit))
        .then_some(unit)
}

fn filter_selection<'a>(
    ids: &[ObjectId],
    clicked: ObjectId,
    by_type: bool,
    remove: bool,
    template: impl Fn(ObjectId) -> Option<&'a str>,
) -> Option<Vec<ObjectId>> {
    if !ids.contains(&clicked) {
        return None;
    }
    let kind = template(clicked)?;
    Some(
        ids.iter()
            .copied()
            .filter(|&id| {
                template(id).is_some_and(|name| {
                    let matched = if by_type {
                        kind.eq_ignore_ascii_case(name)
                    } else {
                        id == clicked
                    };
                    matched != remove
                })
            })
            .collect(),
    )
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn select_hud_portrait(&mut self, id: ObjectId, by_type: bool, remove: bool) {
        let ids = self.ui_selected_ids(self.current_player_id);
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return;
        };
        if let Some(selection) = filter_selection(&ids, id, by_type, remove, |id| {
            owned(frame, id).map(|unit| unit.template_name.as_str())
        }) {
            self.host_set_selection(self.current_player_id, selection);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_click_modifiers_filter_the_live_selection_without_reordering_it() {
        let [a, b, c, stale] = [7, 8, 9, 10].map(ObjectId);
        let select = |id, by_type, remove| {
            filter_selection(&[a, b, c], id, by_type, remove, |id| {
                Some(if id == b { "Dozer" } else { "Ranger" })
            })
        };
        assert_eq!(select(c, false, false), Some(vec![c]));
        assert_eq!(select(c, false, true), Some(vec![a, b]));
        assert_eq!(select(c, true, false), Some(vec![a, c]));
        assert_eq!(select(c, true, true), Some(vec![b]));
        assert_eq!(select(stale, false, false), None);
    }
}
