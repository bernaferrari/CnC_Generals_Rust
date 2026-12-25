#[cfg(test)]
mod integration_tests {
    use super::super::*;
    use crate::test_support::with_receiving_ui;
    use crate::input::{KeyCode, KeyModifiers, MouseButton};
    use std::time::Instant;

    fn noop_window_query(_x: i32, _y: i32, _ui: &mut crate::message_stream::ReceivingUi<'_>) -> bool {
        false
    }

}
