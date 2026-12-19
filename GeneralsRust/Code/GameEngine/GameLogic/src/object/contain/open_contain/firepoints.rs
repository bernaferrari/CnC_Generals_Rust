//! Firepoint transform caching, occupant redeployment, and world partition add/remove.

use super::{FirePointMatrix, MAX_FIRE_POINTS, OpenContain};
use crate::ai::the_ai;
use crate::common::{Coord3D, GameResult, Matrix3D, ObjectID, TurretType};

impl OpenContain {
    fn fire_point_matrix_from_transform(transform: Matrix3D) -> FirePointMatrix {
        let columns = transform.to_cols_array_2d();
        [
            [columns[0][0], columns[1][0], columns[2][0], columns[3][0]],
            [columns[0][1], columns[1][1], columns[2][1], columns[3][1]],
            [columns[0][2], columns[1][2], columns[2][2], columns[3][2]],
        ]
    }

    fn fire_point_matrix_from_position(pos: Coord3D) -> FirePointMatrix {
        let transform = Matrix3D::from_translation(pos);
        Self::fire_point_matrix_from_transform(transform)
    }

    fn fire_point_position(matrix: &FirePointMatrix) -> Coord3D {
        Coord3D::new(matrix[0][3], matrix[1][3], matrix[2][3])
    }

    fn fire_point_transform(matrix: &FirePointMatrix) -> Matrix3D {
        Matrix3D::from_cols_array_2d(&[
            [matrix[0][0], matrix[1][0], matrix[2][0], 0.0],
            [matrix[0][1], matrix[1][1], matrix[2][1], 0.0],
            [matrix[0][2], matrix[1][2], matrix[2][2], 0.0],
            [matrix[0][3], matrix[1][3], matrix[2][3], 1.0],
        ])
    }

    fn reset_fire_point_cache(&mut self) {
        self.no_fire_points_in_art = false;
        self.fire_point_start = -1;
        self.fire_point_next = 0;
        self.fire_point_size = 0;
    }

    /// Redeploy occupants (can be overridden)
    pub fn redeploy_occupants(&mut self) -> GameResult<()> {
        let contained_ids = self.contained_object_ids.clone();
        self.redeploy_objects(&contained_ids)
    }

    pub(in crate::object::contain) fn begin_owned_redeployment(&mut self) -> Vec<ObjectID> {
        self.reset_fire_point_cache();
        self.contained_object_ids.iter().rev().copied().collect()
    }

    pub(in crate::object::contain) fn owned_next_firepoint(
        &mut self,
        bones: &[Matrix3D],
    ) -> Option<Matrix3D> {
        if self.fire_point_size == 0 && !self.no_fire_points_in_art {
            self.fire_point_size = bones.len().min(MAX_FIRE_POINTS) as i32;
            for (index, matrix) in bones.iter().take(MAX_FIRE_POINTS).enumerate() {
                self.fire_points[index] = Self::fire_point_matrix_from_transform(*matrix);
            }
            self.no_fire_points_in_art = self.fire_point_size == 0;
        }
        if self.no_fire_points_in_art {
            None
        } else {
            Some(Self::fire_point_transform(
                &self.fire_points[self.fire_point_next as usize],
            ))
        }
    }

    pub(in crate::object::contain) fn owned_firepoint_index(&self) -> usize {
        self.fire_point_next as usize
    }

    pub(in crate::object::contain) fn advance_owned_firepoint(&mut self) {
        if self.fire_point_size > 0 {
            self.fire_point_next = (self.fire_point_next + 1) % self.fire_point_size;
        }
    }

    pub fn redeploy_riders_at(&mut self, owner_pos: &Coord3D, fire_points: &[Matrix3D]) {
        let ids = self.contained_object_ids.clone();
        let count = fire_points.len();
        self.fire_point_start = -1;
        self.fire_point_next = 0;
        self.fire_point_size = count as i32;
        let mut cursor = 0;
        for obj_id in ids.iter().rev() {
            let Some(obj) = self.objects().get_object(*obj_id) else {
                continue;
            };
            let Ok(mut guard) = obj.try_write() else {
                continue;
            };
            if count == 0 {
                let _ = guard.set_position(owner_pos);
                continue;
            }
            let matrix = fire_points[cursor];
            if self.is_enclosing_container_for(&guard) {
                let (_, _, pos) = matrix.to_scale_rotation_translation();
                let _ = guard.set_position(&pos);
            } else {
                guard.set_transform_matrix(&matrix);
            }
            cursor = (cursor + 1) % count;
            self.fire_point_next = cursor as i32;
        }
        let stored = count.min(MAX_FIRE_POINTS);
        self.fire_point_size = stored as i32;
        self.no_fire_points_in_art = stored == 0;
        for index in 0..stored {
            self.fire_points[index] = Self::fire_point_matrix_from_transform(fire_points[index]);
        }
        if stored == 0 {
            self.fire_point_next = 0;
        }
        if stored > 0 && self.fire_point_next >= stored as i32 {
            self.fire_point_next %= stored as i32;
        }
    }

    pub(crate) fn redeploy_objects(&mut self, contained_ids: &[ObjectID]) -> GameResult<()> {
        self.reset_fire_point_cache();

        for &obj_id in contained_ids.iter().rev() {
            self.put_obj_at_next_fire_point(obj_id)?;
        }
        Ok(())
    }

    fn put_obj_at_next_fire_point(&mut self, obj_id: ObjectID) -> GameResult<()> {
        let owner_id = self.get_object_id();
        if owner_id == crate::common::INVALID_ID {
            return Ok(());
        }
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        if self.fire_point_size == 0 && !self.no_fire_points_in_art {
            let fire_points = self
                .objects()
                .with_object(owner_id, |owner_guard| {
                    owner_guard.get_multi_logical_bone_position("FIREPOINT", MAX_FIRE_POINTS)
                })
                .unwrap_or_default();

            self.fire_point_size = fire_points.len() as i32;
            if self.fire_point_size == 0 {
                self.no_fire_points_in_art = true;
            } else {
                for (index, pos) in fire_points.into_iter().enumerate().take(MAX_FIRE_POINTS) {
                    self.fire_points[index] = Self::fire_point_matrix_from_position(pos);
                }
            }
        }

        let pos = if self.no_fire_points_in_art {
            self.objects()
                .with_object(owner_id, |owner_guard| *owner_guard.get_position())
                .unwrap_or_else(|| Coord3D::new(0.0, 0.0, 0.0))
        } else if self.module_data.read().passengers_in_turret {
            let firepoint = format!("FIREPOINT{:02}", self.fire_point_next + 1);
            if let Some((pos, matrix)) = self.objects().with_object(owner_id, |owner_guard| {
                let (_, pos, matrix) = owner_guard
                    .get_single_logical_bone_position_on_turret(TurretType::Primary, &firepoint);
                (pos, matrix)
            }) {
                self.fire_points[self.fire_point_next as usize] =
                    Self::fire_point_matrix_from_transform(matrix);
                pos
            } else {
                Coord3D::new(0.0, 0.0, 0.0)
            }
        } else {
            Self::fire_point_position(&self.fire_points[self.fire_point_next as usize])
        };

        if let Ok(mut guard) = obj.write() {
            if self.is_enclosing_container_for(&guard) {
                if let Err(err) = guard.set_position(&pos) {
                    log::warn!(
                        "OpenContain::put_obj_at_next_fire_point failed to place object {}: {}",
                        guard.get_id(),
                        err
                    );
                }
            } else {
                let matrix = if self.no_fire_points_in_art {
                    Matrix3D::from_translation(pos)
                } else {
                    Self::fire_point_transform(&self.fire_points[self.fire_point_next as usize])
                };
                guard.set_transform_matrix(&matrix);
            }
        }

        if self.fire_point_size > 0 {
            self.fire_point_next += 1;
            if self.fire_point_next >= self.fire_point_size {
                self.fire_point_next = 0;
            }
        }

        Ok(())
    }

    pub(crate) fn add_or_remove_obj_from_world(
        &mut self,
        obj_id: ObjectID,
        add: bool,
    ) -> GameResult<()> {
        let Some(obj) = self.objects().get_object(obj_id) else {
            return Ok(());
        };

        if add {
            if let Ok(mut guard) = obj.try_write() {
                let _ = guard.register_in_partition_manager();
                if let Some(drawable) = guard.get_drawable()
                    && let Ok(mut draw_guard) = drawable.try_write()
                {
                    let _ = draw_guard.set_drawable_hidden(false);
                }
            }
        } else if let Ok(mut guard) = obj.try_write() {
            guard.leave_group();
            if let Some(drawable) = guard.get_drawable()
                && let Ok(mut draw_guard) = drawable.try_write()
            {
                let _ = draw_guard.set_drawable_hidden(true);
            }
        }
        if let Ok(guard) = obj.try_read() {
            let pos = *guard.get_position();
            drop(guard);
            if add {
                Self::add_to_pathfind_map(obj_id, pos);
            } else {
                if let Some(partition) = crate::helpers::ThePartitionManager::get() {
                    partition.unregister_object(obj_id);
                }
                let ai_store = the_ai();
                if let Ok(ai_guard) = ai_store.read()
                    && let Some(pathfinder) = ai_guard.pathfinder()
                    && let Ok(mut pf) = pathfinder.try_write()
                {
                    pf.remove_object_from_map(obj_id, &[pos]);
                }
            }
        }

        let contained_ids = obj.try_read().ok().and_then(|guard| {
            let contain = guard.get_contain()?;
            contain
                .try_lock()
                .ok()
                .map(|contain_guard| contain_guard.get_contained_objects().into_owned())
        });
        for child_id in contained_ids.unwrap_or_default() {
            let Some(child) = self.objects().get_object(child_id) else {
                continue;
            };
            let should_recurse = obj.try_read().ok().and_then(|obj_guard| {
                let contain = obj_guard.get_contain()?;
                let child_guard = child.try_read().ok()?;
                contain
                    .try_lock()
                    .ok()
                    .map(|contain_guard| !contain_guard.is_enclosing_container_for(&*child_guard))
            });
            if should_recurse.unwrap_or(false) {
                let _ = self.add_or_remove_obj_from_world(child_id, add);
            }
        }

        Ok(())
    }
}
