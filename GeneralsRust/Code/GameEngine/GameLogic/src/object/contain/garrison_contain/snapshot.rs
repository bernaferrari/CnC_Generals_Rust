impl GarrisonContain {
    /// Serialize state for save/load
    pub fn save_state(&self) -> GameResult<HashMap<String, Vec<u8>>> {
        let mut state = self.base.save_state()?;

        fn push_f32(out: &mut Vec<u8>, value: f32) {
            out.extend_from_slice(&value.to_le_bytes());
        }

        fn push_u32(out: &mut Vec<u8>, value: u32) {
            out.extend_from_slice(&value.to_le_bytes());
        }

        // Save garrison points in use
        state.insert(
            "garrison_points_in_use".to_string(),
            (self.garrison_points_in_use as u32).to_le_bytes().to_vec(),
        );

        // Save original team + hide flag
        let original_team_id = self
            .original_team
            .as_ref()
            .and_then(|team| team.upgrade())
            .and_then(|team| team.read().ok().map(|guard| guard.get_id()))
            .unwrap_or(crate::team::TEAM_ID_INVALID);
        state.insert(
            "original_team_id".to_string(),
            (original_team_id as u32).to_le_bytes().to_vec(),
        );
        state.insert(
            "hide_garrisoned_state".to_string(),
            vec![if self.hide_garrisoned_state_from_non_allies {
                1
            } else {
                0
            }],
        );

        // Save garrison point data
        let mut point_data = Vec::with_capacity(MAX_GARRISON_POINTS * 5 * 4);
        for point in &self.garrison_point_data {
            let object_id = point.object_id;
            let target_id = point.target_id;
            let effect_id = point.effect_id.unwrap_or(0);
            push_u32(&mut point_data, object_id as u32);
            push_u32(&mut point_data, target_id as u32);
            push_u32(&mut point_data, point.place_frame);
            push_u32(&mut point_data, point.last_effect_frame);
            push_u32(&mut point_data, effect_id);
        }
        state.insert("garrison_point_data".to_string(), point_data);

        // Save garrison point positions
        let mut garrison_points_data =
            Vec::with_capacity(MAX_GARRISON_POINT_CONDITIONS * MAX_GARRISON_POINTS * 3 * 4);
        for condition in &self.garrison_points {
            for point in condition {
                push_f32(&mut garrison_points_data, point.x);
                push_f32(&mut garrison_points_data, point.y);
                push_f32(&mut garrison_points_data, point.z);
            }
        }
        state.insert("garrison_points".to_string(), garrison_points_data);

        state.insert(
            "garrison_points_initialized".to_string(),
            vec![if self.garrison_points_initialized {
                1
            } else {
                0
            }],
        );
        // Save rally info
        state.insert(
            "rally_valid".to_string(),
            vec![if self.rally_valid { 1 } else { 0 }],
        );
        let mut rally_bytes = Vec::with_capacity(12);
        push_f32(&mut rally_bytes, self.exit_rally_point.x);
        push_f32(&mut rally_bytes, self.exit_rally_point.y);
        push_f32(&mut rally_bytes, self.exit_rally_point.z);
        state.insert("exit_rally_point".to_string(), rally_bytes);

        Ok(state)
    }

    /// Deserialize state for save/load
    pub fn load_state(&mut self, state: &HashMap<String, Vec<u8>>) -> GameResult<()> {
        self.base.load_state(state)?;

        fn read_f32(data: &[u8], offset: &mut usize) -> Option<f32> {
            if *offset + 4 > data.len() {
                return None;
            }
            let value = f32::from_le_bytes(data[*offset..*offset + 4].try_into().ok()?);
            *offset += 4;
            Some(value)
        }

        fn read_u32(data: &[u8], offset: &mut usize) -> Option<u32> {
            if *offset + 4 > data.len() {
                return None;
            }
            let value = u32::from_le_bytes(data[*offset..*offset + 4].try_into().ok()?);
            *offset += 4;
            Some(value)
        }

        if let Some(data) = state.get("garrison_points_in_use") {
            if data.len() >= 4 {
                self.garrison_points_in_use =
                    u32::from_le_bytes(data[0..4].try_into().map_err(|_| "Invalid data")?) as usize;
            }
        }

        if let Some(data) = state.get("original_team_id") {
            if data.len() >= 4 {
                let team_id = u32::from_le_bytes(data[0..4].try_into().map_err(|_| "Invalid data")?)
                    as crate::team::TeamID;
                if team_id != crate::team::TEAM_ID_INVALID {
                    if let Some(team) = self.base.find_world_team(team_id) {
                        self.original_team = Some(Arc::downgrade(&team));
                    }
                } else {
                    self.original_team = None;
                }
            }
        }

        if let Some(data) = state.get("hide_garrisoned_state") {
            self.hide_garrisoned_state_from_non_allies = data.first().copied().unwrap_or(0) != 0;
        }

        if let Some(data) = state.get("garrison_point_data") {
            let mut offset = 0usize;
            for point in &mut self.garrison_point_data {
                let object_id = read_u32(data, &mut offset).unwrap_or(INVALID_ID as u32);
                let target_id = read_u32(data, &mut offset).unwrap_or(INVALID_ID as u32);
                point.place_frame = read_u32(data, &mut offset).unwrap_or(0);
                point.last_effect_frame = read_u32(data, &mut offset).unwrap_or(0);
                let effect_id = read_u32(data, &mut offset).unwrap_or(0);

                point.object_id = if object_id == INVALID_ID as u32 {
                    INVALID_ID
                } else {
                    object_id as ObjectID
                };
                point.target_id = if target_id == INVALID_ID as u32 {
                    INVALID_ID
                } else {
                    target_id as ObjectID
                };
                point.effect_id = if effect_id == 0 {
                    None
                } else {
                    Some(effect_id)
                };
                point.effect = None;
            }
        }

        if let Some(data) = state.get("garrison_points") {
            let mut offset = 0usize;
            for condition in &mut self.garrison_points {
                for point in condition {
                    if let (Some(x), Some(y), Some(z)) = (
                        read_f32(data, &mut offset),
                        read_f32(data, &mut offset),
                        read_f32(data, &mut offset),
                    ) {
                        *point = Coord3D::new(x, y, z);
                    }
                }
            }
        }

        if let Some(data) = state.get("garrison_points_initialized") {
            self.garrison_points_initialized = data.first().copied().unwrap_or(0) != 0;
        }
        self.station_garrison_points_initialized = false;
        self.station_point_list.clear();

        if let Some(data) = state.get("rally_valid") {
            self.rally_valid = data.first().copied().unwrap_or(0) != 0;
        }
        if let Some(data) = state.get("exit_rally_point") {
            let mut offset = 0usize;
            if let (Some(x), Some(y), Some(z)) = (
                read_f32(data, &mut offset),
                read_f32(data, &mut offset),
                read_f32(data, &mut offset),
            ) {
                self.exit_rally_point = Coord3D::new(x, y, z);
            }
        }

        Ok(())
    }

    /// Post-process after loading to reconnect object/effect pointers
    pub fn load_post_process(&mut self) -> GameResult<()> {

        self.base.load_post_process()?;

        for point in &mut self.garrison_point_data {
            if point.object_id != INVALID_ID {
                let resolved = self.base.objects().get_object(point.object_id).or_else(|| {
                    self.base.objects().get_object(point.object_id)
                });
                if resolved.is_none() {
                    return Err("GarrisonContain::load_post_process: missing object".into());
                }
            }

            if let Some(effect_id) = point.effect_id {
                if effect_id != 0 {
                    if let Some(client) = TheGameClient::get() {
                        let effect = client.get_drawable_arc(effect_id);
                        if effect.is_none() {
                            return Err("GarrisonContain::load_post_process: missing effect".into());
                        }
                        point.effect = effect;
                    }
                } else {
                    point.effect = None;
                }
            }
        }

        Ok(())
    }
}
