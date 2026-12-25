//! Local WindowManager instances and actual public file loaders; no shared test mutex.
use super::*;

struct Baseline {
    count: usize,
    focus: Option<Rc<RefCell<GameWindow>>>,
    roots: Vec<Rc<RefCell<GameWindow>>>,
    layouts: Vec<Rc<RefCell<WindowLayout>>>,
    lookup: HashMap<WindowId, Weak<RefCell<GameWindow>>>,
    tabs: Vec<Weak<RefCell<GameWindow>>>,
    deferred: VecDeque<Rc<RefCell<GameWindow>>>,
}
impl Baseline {
    fn capture(manager: &WindowManager) -> Self {
        Self {
            count: manager.window_count,
            focus: manager.get_focus(),
            roots: manager.root_windows.clone(),
            layouts: manager.layouts.clone(),
            lookup: manager.window_by_id.clone(),
            tabs: manager.tab_list.clone(),
            deferred: manager.destroy_queue.clone(),
        }
    }
    fn assert_restored(&self, manager: &WindowManager) {
        assert_eq!(manager.window_count, self.count);
        match (manager.get_focus(), &self.focus) {
            (Some(actual), Some(expected)) => assert!(Rc::ptr_eq(&actual, expected)),
            (None, None) => {}
            _ => panic!("layout failure changed the preexisting focus"),
        }
        assert_eq!(manager.root_windows.len(), self.roots.len());
        for (actual, expected) in manager.root_windows.iter().zip(&self.roots) {
            assert!(Rc::ptr_eq(actual, expected));
        }
        assert_eq!(manager.layouts.len(), self.layouts.len());
        for (actual, expected) in manager.layouts.iter().zip(&self.layouts) {
            assert!(Rc::ptr_eq(actual, expected));
        }
        assert_eq!(manager.window_by_id.len(), self.lookup.len());
        for (id, expected) in &self.lookup {
            assert!(Weak::ptr_eq(
                manager.window_by_id.get(id).unwrap(),
                expected
            ));
        }
        assert_eq!(manager.tab_list.len(), self.tabs.len());
        for (actual, expected) in manager.tab_list.iter().zip(&self.tabs) {
            assert!(Weak::ptr_eq(actual, expected));
        }
        assert_eq!(manager.destroy_queue.len(), self.deferred.len());
        for (actual, expected) in manager.destroy_queue.iter().zip(&self.deferred) {
            assert!(Rc::ptr_eq(actual, expected));
        }
        for window in &self.roots {
            assert!(
                !window
                    .borrow()
                    .get_status()
                    .contains(WindowStatus::DESTROYED)
            );
        }
    }
}
fn root(name: &str) -> String {
    format!(
        "WINDOW\nWINDOWTYPE=USER;\nNAME=\"{name}\";\nSTATUS=ENABLED+TABSTOP;\nSCREENRECT=0 0 100 100;\nEND\n"
    )
}
fn install_selected_original_radio(manager: &mut WindowManager) -> (u32, u32) {
    let existing_id = NameKeyGenerator::name_to_key("Existing") as WindowId;
    let gadget_id = if existing_id > 0 {
        existing_id as u32
    } else {
        0
    };
    let group_id = 77;
    let group = RadioButtonGroup::new(group_id);
    let mut original = RadioButton::new(gadget_id, 0, 0, 10, group.clone());
    original.select();
    manager
        .window_by_id
        .get(&existing_id)
        .unwrap()
        .upgrade()
        .unwrap()
        .borrow_mut()
        .set_widget(WindowWidget::RadioButton(original));
    manager.radio_groups.insert(group_id, group);
    (group_id, gadget_id)
}

