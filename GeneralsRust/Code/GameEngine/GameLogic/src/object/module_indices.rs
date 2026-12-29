//! Interface lists refer to the same modules in authored order. Update registrations
//! have a separate lifetime because the scheduler must unregister their proxies.
use super::ModuleInterfaceType;

#[derive(Default)]
pub(super) struct ModuleIndices {
    pub(super) body: Vec<usize>,
    pub(super) die: Vec<usize>,
    pub(super) update: Vec<usize>,
    pub(super) collide: Vec<usize>,
    pub(super) contain: Vec<usize>,
    pub(super) upgrade: Vec<usize>,
}

impl ModuleIndices {
    pub(super) fn rebuild(&mut self, masks: impl IntoIterator<Item = ModuleInterfaceType>) {
        self.body.clear();
        self.die.clear();
        self.update.clear();
        self.collide.clear();
        self.contain.clear();
        self.upgrade.clear();

        for (index, mask) in masks.into_iter().enumerate() {
            let has = |kind: ModuleInterfaceType| mask.0 & kind.0 != 0;
            if has(ModuleInterfaceType::BODY) {
                self.body.push(index);
            }
            if has(ModuleInterfaceType::DIE) {
                self.die.push(index);
            }
            // A container's update runs through its containment interface.
            if has(ModuleInterfaceType::UPDATE) && !has(ModuleInterfaceType::CONTAIN) {
                self.update.push(index);
            }
            if has(ModuleInterfaceType::COLLIDE) {
                self.collide.push(index);
            }
            if has(ModuleInterfaceType::CONTAIN) {
                self.contain.push(index);
            }
            if has(ModuleInterfaceType::UPGRADE) {
                self.upgrade.push(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ModuleIndices, ModuleInterfaceType as Interface};

    #[test]
    fn rebuilding_preserves_module_order_and_excludes_containers_from_general_updates() {
        let mut indices = ModuleIndices::default();
        indices.rebuild([
            Interface::BODY | Interface::DIE,
            Interface::UPDATE | Interface::COLLIDE,
            Interface::CONTAIN | Interface::UPDATE,
            Interface::UPGRADE | Interface::UPDATE | Interface::DIE,
        ]);
        assert_eq!(indices.body, [0]);
        assert_eq!(indices.die, [0, 3]);
        assert_eq!(indices.update, [1, 3]);
        assert_eq!(indices.collide, [1]);
        assert_eq!(indices.contain, [2]);
        assert_eq!(indices.upgrade, [3]);

        indices.rebuild([Interface::UPDATE]);
        assert_eq!(indices.update, [0]);
        assert!(indices.body.is_empty());
        assert!(indices.die.is_empty());
        assert!(indices.collide.is_empty());
        assert!(indices.contain.is_empty());
        assert!(indices.upgrade.is_empty());
    }
}
