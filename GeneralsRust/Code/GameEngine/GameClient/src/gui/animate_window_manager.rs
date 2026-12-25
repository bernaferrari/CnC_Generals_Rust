use std::cell::RefCell;
use std::rc::Rc;

pub use crate::gui::{AnimateWindowManager, AnimationType, GameWindow};

pub fn init(manager: &mut AnimateWindowManager) {
    manager.init();
}

pub fn reset(manager: &mut AnimateWindowManager) {
    manager.reset();
}

pub fn update(manager: &mut AnimateWindowManager) {
    manager.update();
}

pub fn reverse_animate_window(manager: &mut AnimateWindowManager) {
    manager.reverse_animate_window();
}

pub fn reset_to_rest_position(manager: &mut AnimateWindowManager) {
    manager.reset_to_rest_position();
}
