//! Authored OpenContain exit configuration and the owning container's cursor.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenContainExit {
    pub path_count: i32,
    pub door_open_time: u32,
}

/// The saved C++ OpenContain::m_whichExitPath value.
///
/// A zero in the Rust state denotes a container that has yet to choose its
/// first path. Selecting a path never changes the cursor by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ExitPathCursor(i32);

impl ExitPathCursor {
    pub const fn from_saved(value: i32) -> Self {
        Self(value)
    }

    pub const fn saved(self) -> i32 {
        self.0
    }

    pub fn select(self, count: i32) -> Option<ExitPath> {
        match count {
            ..=0 => None,
            1 => Some(ExitPath {
                index: None,
                next: self,
            }),
            _ => {
                let index = (self.0.max(1) - 1) % count + 1;
                Some(ExitPath {
                    index: Some(index),
                    next: Self(index % count + 1),
                })
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitPath {
    index: Option<i32>,
    pub next: ExitPathCursor,
}

impl ExitPath {
    pub fn bone_names(self) -> (String, String) {
        match self.index {
            Some(index) => (format!("ExitStart{index:02}"), format!("ExitEnd{index:02}")),
            None => ("ExitStart".into(), "ExitEnd".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_and_single_paths_do_not_rotate_the_cursor() {
        let cursor = ExitPathCursor::from_saved(6);
        assert!(cursor.select(-1).is_none());
        assert!(cursor.select(0).is_none());
        let path = cursor.select(1).unwrap();
        assert_eq!(path.bone_names(), ("ExitStart".into(), "ExitEnd".into()));
        assert_eq!(path.next, cursor);
    }

    #[test]
    fn signed_width_cursor_rotates_without_truncation() {
        let initial = ExitPathCursor::default().select(260).unwrap();
        assert_eq!(initial.bone_names().0, "ExitStart01");
        assert_eq!(initial.next.saved(), 2);
        let wide = ExitPathCursor::from_saved(256).select(260).unwrap();
        assert_eq!(wide.bone_names().1, "ExitEnd256");
        assert_eq!(wide.next.saved(), 257);
        let last = ExitPathCursor::from_saved(260).select(260).unwrap();
        assert_eq!(last.bone_names().0, "ExitStart260");
        assert_eq!(last.next.saved(), 1);
    }
}
