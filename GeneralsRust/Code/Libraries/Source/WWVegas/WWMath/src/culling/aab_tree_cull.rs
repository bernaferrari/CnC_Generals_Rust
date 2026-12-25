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

//! Axis-Aligned Bounding Box Tree culling system implementation.
//!
//! This culling system uses a hierarchical spatial partitioning structure
//! that adapts to the geometry placed in it and can therefore cull objects
//! more efficiently than uniform grid systems.

use super::{CollisionMath, CullStats, Cullable};
use crate::{AABox, AAPlane, AxisEnum, Frustum, MinMaxAABox, Vector3};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;

/// Split choice information for tree partitioning
#[derive(Debug)]
struct SplitChoice {
    cost: f32,
    front_count: usize,
    back_count: usize,
    front_box: MinMaxAABox,
    back_box: MinMaxAABox,
    plane: AAPlane,
}

impl SplitChoice {
    fn new() -> Self {
        Self {
            cost: f32::MAX,
            front_count: 0,
            back_count: 0,
            front_box: MinMaxAABox::empty(),
            back_box: MinMaxAABox::empty(),
            plane: AAPlane::new(AxisEnum::XNormal, 0.0),
        }
    }
}

/// Node in the AAB tree structure
pub struct AABTreeNode {
    /// Unique index for this node
    pub index: u32,
    /// Bounding box of the node
    pub bbox: AABox,
    /// Parent node
    pub parent: Option<Rc<RefCell<AABTreeNode>>>,
    /// Front child node
    pub front: Option<Rc<RefCell<AABTreeNode>>>,
    /// Back child node  
    pub back: Option<Rc<RefCell<AABTreeNode>>>,
    /// Objects contained in this node
    pub objects: Vec<Arc<dyn Cullable>>,
    /// User data field
    pub user_data: u32,
}

impl AABTreeNode {
    fn new() -> Self {
        Self {
            index: 0,
            bbox: AABox::new(Vector3::ZERO, Vector3::ZERO),
            parent: None,
            front: None,
            back: None,
            objects: Vec::new(),
            user_data: 0,
        }
    }

    fn add_object(&mut self, obj: Arc<dyn Cullable>, update_bounds: bool) {
        self.objects.push(obj.clone());

        if update_bounds {
            if self.objects.len() == 1 && self.front.is_none() && self.back.is_none() {
                // First object and no children - use object's bbox
                self.bbox = obj.get_cull_box();
            } else {
                // Expand to include new object
                self.bbox.add_box(&obj.get_cull_box());
            }
        }
    }

    fn remove_object(&mut self, obj_id: u64) -> bool {
        let initial_len = self.objects.len();
        self.objects.retain(|o| o.get_id() != obj_id);
        self.objects.len() != initial_len
    }

    fn object_count(&self) -> usize {
        self.objects.len()
    }

    fn compute_volume(&self) -> f32 {
        self.bbox.volume()
    }

    /// Partition this node based on contained objects
    fn partition(&mut self, holdrand: &mut u32) {
        if self.object_count() <= 2 {
            return;
        }

        // Create array of bounding boxes
        let boxes: Vec<AABox> = self.objects.iter().map(|obj| obj.get_cull_box()).collect();

        // Select splitting plane
        let split_choice = self.select_splitting_plane(&boxes, holdrand);

        if split_choice.cost == f32::MAX {
            return; // No good split found
        }

        // Create child nodes
        let mut front_node = AABTreeNode::new();
        let mut back_node = AABTreeNode::new();

        // Split objects
        self.split_objects(&split_choice, &mut front_node, &mut back_node);

        // Create children if they have objects
        if front_node.object_count() > 0 {
            front_node.bbox = AABox::from(split_choice.front_box);
            let front_rc = Rc::new(RefCell::new(front_node));
            self.front = Some(front_rc.clone());
            front_rc.borrow_mut().partition(holdrand);
        }

        if back_node.object_count() > 0 {
            back_node.bbox = AABox::from(split_choice.back_box);
            let back_rc = Rc::new(RefCell::new(back_node));
            self.back = Some(back_rc.clone());
            back_rc.borrow_mut().partition(holdrand);
        }
    }

    fn select_splitting_plane(&self, boxes: &[AABox], holdrand: &mut u32) -> SplitChoice {
        const MAX_TRIES: usize = 300;
        let mut best_choice = SplitChoice::new();

        let obj_count = boxes.len();
        let tries = std::cmp::min(MAX_TRIES, obj_count);

        for _ in 0..tries {
            let obj_index = c_runtime_rand(holdrand) as usize % obj_count; // aabtreecull.cpp:1305
            let bbox = boxes[obj_index];

            // Try each face of the bounding box
            for face in 0..6 {
                let plane = match face {
                    0 => AAPlane::new(AxisEnum::XNormal, bbox.center.x + bbox.extent.x),
                    1 => AAPlane::new(AxisEnum::XNormal, bbox.center.x - bbox.extent.x),
                    2 => AAPlane::new(AxisEnum::YNormal, bbox.center.y + bbox.extent.y),
                    3 => AAPlane::new(AxisEnum::YNormal, bbox.center.y - bbox.extent.y),
                    4 => AAPlane::new(AxisEnum::ZNormal, bbox.center.z + bbox.extent.z),
                    5 => AAPlane::new(AxisEnum::ZNormal, bbox.center.z - bbox.extent.z),
                    _ => continue,
                };

                let choice = self.compute_score(&plane, boxes);
                if choice.cost < best_choice.cost {
                    best_choice = choice;
                }
            }
        }

        best_choice
    }

    fn compute_score(&self, plane: &AAPlane, boxes: &[AABox]) -> SplitChoice {
        let mut choice = SplitChoice::new();
        choice.plane = plane.clone();

        for bbox in boxes {
            if self.point_in_front_of_plane(plane, bbox.center) {
                choice.front_count += 1;
                choice.front_box.add_aabox(bbox);
            } else {
                choice.back_count += 1;
                choice.back_box.add_aabox(bbox);
            }
        }

        // Compute cost
        let back_cost = choice.back_box.volume() * choice.back_count as f32;
        let front_cost = choice.front_box.volume() * choice.front_count as f32;
        choice.cost = front_cost + back_cost;

        if choice.front_count == 0 || choice.back_count == 0 {
            choice.cost = f32::MAX;
        }

        choice
    }

    fn point_in_front_of_plane(&self, plane: &AAPlane, point: Vector3) -> bool {
        let distance = match plane.normal {
            AxisEnum::XNormal => point.x - plane.dist,
            AxisEnum::YNormal => point.y - plane.dist,
            AxisEnum::ZNormal => point.z - plane.dist,
        };
        distance >= 0.0
    }

    fn split_objects(
        &mut self,
        split_choice: &SplitChoice,
        front_node: &mut AABTreeNode,
        back_node: &mut AABTreeNode,
    ) {
        // Extract the plane information to avoid borrowing self
        let plane_normal = split_choice.plane.normal;
        let plane_dist = split_choice.plane.dist;

        for obj in self.objects.drain(..) {
            let center = obj.get_cull_box().center;
            let distance = match plane_normal {
                AxisEnum::XNormal => center.x - plane_dist,
                AxisEnum::YNormal => center.y - plane_dist,
                AxisEnum::ZNormal => center.z - plane_dist,
            };

            if distance >= 0.0 {
                front_node.add_object(obj, true);
            } else {
                back_node.add_object(obj, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Matrix3D, Vector2};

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

    #[test]
    fn test_aab_tree_node() {
        let mut node = AABTreeNode::new();
        let obj: Arc<dyn Cullable> = Arc::new(TestObject::new(
            1,
            Vector3::ZERO,
            Vector3::new(1.0, 1.0, 1.0),
        ));

        node.add_object(obj, true);
        assert_eq!(node.object_count(), 1);
        assert_ne!(node.bbox.extent, Vector3::ZERO);

        assert!(node.remove_object(1));
        assert_eq!(node.object_count(), 0);
    }

    #[test]
    fn test_split_choice() {
        let choice = SplitChoice::new();
        assert_eq!(choice.cost, f32::MAX);
        assert_eq!(choice.front_count, 0);
        assert_eq!(choice.back_count, 0);
    }

}

/// MSVC CRT `rand()` (the source C++ `AABTreeCullSystemClass::Select_Splitting_Plane` uses) over an explicit
/// `holdrand` stream that starts at 1 for each build: `holdrand = holdrand * 214013
/// + 2531011`, result bits 16..30.
fn c_runtime_rand(holdrand: &mut u32) -> u32 {
    *holdrand = holdrand.wrapping_mul(214_013).wrapping_add(2_531_011);
    (*holdrand >> 16) & 0x7fff
}
