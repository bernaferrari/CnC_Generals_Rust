// Command & Conquer Generals Zero Hour
// Copyright 2025 Electronic Arts Inc.
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <http://www.gnu.org/licenses/>.

//! Grid-based culling system implementation.
//!
//! This culling system is designed for dynamic objects (objects which are moving or
//! changing bounding box size). It features O(1) insertion as opposed to
//! the AAB-tree insertion times which are O(logn). Its disadvantages
//! compared to tree-based systems are that it must uniformly divide space.

use super::{CollisionMath, CullStats, Cullable};
use crate::{AABox, Frustum, Vector3};
use std::collections::HashMap;
use std::sync::Arc;

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct TestObject {
        id: u64,
        bbox: AABox,
    }

    impl TestObject {
        fn new(id: u64, center: Vector3, extent: Vector3) -> Self {
            Self {
                id,
                bbox: AABox::new(center, extent),
            }
        }
    }

    impl Cullable for TestObject {
        fn get_cull_box(&self) -> AABox {
            self.bbox
        }

        fn set_cull_box(&mut self, box_: AABox, _just_loaded: bool) {
            self.bbox = box_;
        }

        fn get_id(&self) -> u64 {
            self.id
        }
    }

}
