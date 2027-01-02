//! CPP Player1776 / Team1593: template counting against a supplied object owner.
use super::*;
impl Player {
    pub(super) fn count_object_template(
        &self,
        object: &Object,
        templates: &[Arc<dyn ThingTemplate>],
        ignore_dead: Bool,
        ignore_under_construction: Bool,
        counts: &mut [Int],
    ) {
        if ignore_dead && object.is_effectively_dead() {
            return;
        }
        if ignore_under_construction && object.test_status(ObjectStatusTypes::UnderConstruction) {
            return;
        }
        let actual = object.get_template();
        for (template, count) in templates.iter().zip(counts) {
            if actual.is_equivalent_to(template.as_ref()) {
                *count += 1;
                break;
            }
        }
    }
}
