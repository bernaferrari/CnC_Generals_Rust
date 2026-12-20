use super::*;

pub struct FXList {
    pub(super) nuggets: Vec<Box<dyn FXNugget>>,
}

impl FXList {
    pub fn new() -> Self {
        Self {
            nuggets: Vec::new(),
        }
    }

    /// Compile the effective immutable authoring definition using the same
    /// nugget compiler as INI admission, without installing a mutable owner.
    pub fn from_definition(definition: &game_engine::common::ini::ini_fx_list::FXList) -> Self {
        Self {
            nuggets: definition.nuggets.iter().map(executable_nugget).collect(),
        }
    }

    pub fn add_fx_nugget(&mut self, nugget: Box<dyn FXNugget>) {
        self.nuggets.push(nugget);
    }

    pub fn clear(&mut self) {
        self.nuggets.clear();
    }

    /// Ownerless compatibility entrypoint. Without a receiving world there is
    /// no legitimate visibility answer, so the positional gate fails closed in
    /// the same direction as an uninitialized/missing shroud cell. World-bound
    /// callers use `do_fx_pos_with_visibility`.
    pub fn do_fx_pos(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
    ) {
        self.do_fx_pos_with_cell_visibility(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            false,
        );
    }

    /// The original positional gate observed through the driving world's
    /// pinned visibility port.
    pub fn do_fx_pos_with_visibility(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        shroud_visibility: &generals_sim::shroud::ShroudVisibility,
    ) {
        self.do_fx_pos_with_cell_visibility(
            primary,
            primary_mtx,
            primary_speed,
            secondary,
            override_radius,
            fx_pos_cell_is_clear_with_visibility(
                primary,
                fx_local_player_index(),
                shroud_visibility,
            ),
        );
    }

    /// Positional form bound to the world that owns this FX manager bridge.
    /// The visibility decision is unchanged; only tracer/ray inputs observe
    /// that world explicitly.
    pub fn do_fx_pos_with_visibility_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        shroud_visibility: &generals_sim::shroud::ShroudVisibility,
        world: Option<&Arc<WorldServices>>,
    ) {
        if !fx_pos_cell_is_clear_with_visibility(
            primary,
            fx_local_player_index_in_world(world),
            shroud_visibility,
        ) {
            return;
        }
        view_services::with_world_tactical_fx_view_services(world, |view| {
            self.do_fx_pos_visible_with_view_in_world(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
                world,
            );
        });
    }

    pub(super) fn do_fx_pos_visible_with_view_in_world(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        view: &mut FxViewServices<'_>,
        world: Option<&Arc<WorldServices>>,
    ) {
        for nugget in &self.nuggets {
            nugget.do_fx_pos_with_view_in_world(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
                world,
            );
        }
    }

    /// The same CPP doFXPos loop, with positional visibility observed by the
    /// driving world before the client receives its immutable effect inputs.
    pub fn do_fx_pos_with_cell_visibility(
        &self,
        primary: Option<&Coord3D>,
        primary_mtx: Option<&Matrix3D>,
        primary_speed: f32,
        secondary: Option<&Coord3D>,
        override_radius: f32,
        cell_is_clear: bool,
    ) {
        if !cell_is_clear {
            return;
        }
        with_tactical_fx_view_services(|view| {
            self.do_fx_pos_visible_with_view(
                primary,
                primary_mtx,
                primary_speed,
                secondary,
                override_radius,
                view,
            );
        });
    }

    pub fn do_fx_obj_in_world(
        &self,
        primary: Option<&Object>,
        secondary: Option<&Object>,
        world: Option<&Arc<WorldServices>>,
    ) {
        if !fx_obj_is_visible(primary, fx_local_player_index_in_world(world)) {
            return;
        }
        view_services::with_world_tactical_fx_view_services(world, |view| {
            for nugget in &self.nuggets {
                nugget.do_fx_obj_with_view_in_world(primary, secondary, view, world);
            }
        });
    }

    pub fn do_fx_obj(&self, primary: Option<&Object>, secondary: Option<&Object>) {
        if !fx_obj_is_visible(primary, fx_local_player_index()) {
            return;
        }
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_visible_with_view(primary, secondary, view)
        });
    }

    pub fn do_fx_obj_host_in_world(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
        world: Option<&Arc<WorldServices>>,
    ) {
        if primary.is_shrouded {
            return;
        }
        view_services::with_world_tactical_fx_view_services(world, |view| {
            for nugget in &self.nuggets {
                nugget.do_fx_obj_host_with_view_in_world(primary, secondary, view, world);
            }
        });
    }

    pub fn do_fx_obj_host(
        &self,
        primary: &generals_presentation::fx::HostFxObjectPose,
        secondary: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        if primary.is_shrouded {
            return;
        }
        with_tactical_fx_view_services(|view| {
            self.do_fx_obj_host_with_view(primary, secondary, view)
        });
    }
}

impl Default for FXList {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone)]
pub struct FXListStore {
    fx_map: game_engine::common::ini::ini_fx_list::FxCatalog<Arc<FXList>>,
}

impl FXListStore {
    pub fn new() -> Self {
        Self {
            fx_map: game_engine::common::ini::ini_fx_list::FxCatalog::default(),
        }
    }

    pub fn find_fx_list(&self, name: &str) -> Option<Arc<FXList>> {
        if name.eq_ignore_ascii_case("None") {
            return None;
        }
        self.fx_map.find(name).cloned()
    }

    pub fn add_fx_list(&mut self, name: String, fx_list: FXList) {
        self.fx_map.insert(name, Arc::new(fx_list));
    }
    /// Return Sound nuggets in authored order from this catalog.
    pub fn sound_names(&self, name: &str) -> Vec<String> {
        self.find_fx_list(name).map_or_else(Vec::new, |fx| {
            fx.nuggets
                .iter()
                .filter_map(|nugget| nugget.sound_name().map(str::to_string))
                .collect()
        })
    }

    /// Apply a mixed INI source to this catalog without publishing it globally.
    /// C++ clears an existing list before parsing its replacement. A parse
    /// failure in an FXList leaves this receiving catalog unchanged.
    pub fn apply_source(&mut self, source: &str) -> INIResult<usize> {
        let mut candidate = self.clone();
        let mut ini = INI::new();
        let count = ini.with_inline_source(source, |ini| {
            let mut count = 0;
            loop {
                ini.read_line()?;
                if ini.is_eof() {
                    break;
                }
                let tokens = ini.get_line_tokens();
                if tokens
                    .first()
                    .is_some_and(|key| key.eq_ignore_ascii_case("FXList"))
                    && tokens.get(1) != Some(&"=")
                {
                    let (name, definition) = parse_fx_list_entry(ini)?;
                    candidate.add_fx_list(name, FXList::from_definition(&definition));
                    count += 1;
                } else if !tokens.is_empty() {
                    ini.skip_current_definition()?;
                }
            }
            Ok(count)
        })?;
        *self = candidate;
        Ok(count)
    }
}

impl Default for FXListStore {
    fn default() -> Self {
        Self::new()
    }
}

pub fn init_fx_list_store() -> Result<(), Box<dyn std::error::Error>> {
    // Idempotent per Common bag (each engine registers into its own INI).
    let _ = register_block_parser("FXList", parse_fx_list_definition);

    let mut ini = INI::new();
    let default_path = "Data/INI/Default/FXList.ini";
    let override_path = "Data/INI/FXList.ini";
    // C++ `SubsystemInterfaceList::initSubsystem` loads both paths with
    // `INI_LOAD_OVERWRITE`.  Do not probe the host filesystem first: retail
    // INIs normally live in BIG archives and `INI::load` already resolves the
    // engine virtual filesystem before failing closed.
    ini.load(default_path, INILoadType::Overwrite)?;
    ini.load(override_path, INILoadType::Overwrite)?;
    Ok(())
}

fn parse_fx_list_entry(
    ini: &mut INI,
) -> INIResult<(String, game_engine::common::ini::ini_fx_list::FXList)> {
    let tokens = ini.get_line_tokens();
    let name = tokens
        .iter()
        .skip(1)
        .find(|token| **token != "=")
        .ok_or(INIError::InvalidData)?
        .to_string();

    use game_engine::common::ini::ini_fx_list::{FXList as Definition, parse_fx_nugget_definition};
    let mut definition = Definition::new(name.as_str().into());
    loop {
        ini.read_line()?;
        if ini.is_eof() {
            return Err(INIError::EndOfFile);
        }
        let tokens = ini.get_line_tokens();
        let Some(kind) = tokens.first() else {
            continue;
        };
        if kind.eq_ignore_ascii_case("End") {
            break;
        }
        let kind = kind.to_string();
        let mut fields = HashMap::new();
        loop {
            let Some((key, values)) = parse_block_field(ini)? else {
                continue;
            };
            if key.eq_ignore_ascii_case("End") {
                break;
            }
            // C++ applies repeated fields in input order: last value wins.
            fields.insert(key.to_ascii_uppercase(), values.join(" "));
        }
        let nugget =
            parse_fx_nugget_definition(&kind, &fields).map_err(|_| INIError::InvalidData)?;
        definition.add_nugget(nugget);
    }
    Ok((name, definition))
}

pub(super) fn parse_fx_list_definition(ini: &mut INI) -> INIResult<()> {
    let (_name, definition) = parse_fx_list_entry(ini)?;
    game_engine::common::ini::ini_fx_list::get_fx_list_store_mut().add_fx_list(definition);
    Ok(())
}

fn parse_block_field(ini: &mut INI) -> INIResult<Option<(String, Vec<String>)>> {
    ini.read_line()?;
    if ini.is_eof() {
        return Err(INIError::EndOfFile);
    }
    let tokens = ini.get_line_tokens();
    let Some(key) = tokens.first() else {
        return Ok(None);
    };
    if key.eq_ignore_ascii_case("End") {
        return Ok(Some((String::from("End"), Vec::new())));
    }
    let values: Vec<String> = tokens
        .iter()
        .skip(1)
        .filter(|token| **token != "=")
        .map(|token| (*token).to_string())
        .collect();
    Ok(Some((key.to_string(), values)))
}

/// Compile immutable authored data into existing renderer/audio execution adapters.
pub(super) fn executable_nugget(
    definition: &game_engine::common::ini::ini_fx_list::FXNugget,
) -> Box<dyn FXNugget> {
    use game_engine::common::ini::ini_fx_list::{Distribution, FXNugget as Rule, FxRandomVariable};
    let vector = |(x, y, z)| Vec3::new(x, y, z);
    let random = |range: &FxRandomVariable| {
        let mut value = GameClientRandomVariable::new(range.minimum, range.maximum);
        // Particle runtime encodes UNIFORM as 0; unsupported distributions
        // return zero as in C++ release. CONSTANT falls through for unequal bounds.
        value.distribution_type = match range.distribution {
            Distribution::Constant | Distribution::Uniform => 0,
            other => other as u32,
        };
        value
    };
    match definition {
        Rule::Sound { name } => Box::new(SoundFXNugget {
            sound_name: name.as_str().into(),
        }),
        Rule::Tracer {
            name,
            bone_name,
            speed,
            decay_at,
            length,
            width,
            color,
            probability,
        } => Box::new(TracerFXNugget {
            tracer_name: name.as_str().into(),
            bone_name: bone_name.as_str().into(),
            speed: *speed,
            decay_at: *decay_at,
            length: *length,
            width: *width,
            color: vector(*color),
            probability: *probability,
        }),
        Rule::RayEffect {
            name,
            primary_offset,
            secondary_offset,
        } => Box::new(RayEffectFXNugget {
            template_name: name.as_str().into(),
            primary_offset: vector(*primary_offset),
            secondary_offset: vector(*secondary_offset),
        }),
        Rule::LightPulse {
            color,
            radius,
            radius_as_percent_of_object_size,
            increase_frames,
            decrease_frames,
        } => Box::new(LightPulseFXNugget {
            color: vector(*color),
            radius: *radius,
            bounding_circle_pct: *radius_as_percent_of_object_size,
            increase_frames: *increase_frames,
            decrease_frames: *decrease_frames,
        }),
        Rule::ViewShake { shake_type } => Box::new(ViewShakeFXNugget {
            shake_type: *shake_type,
        }),
        Rule::TerrainScorch {
            scorch_type,
            radius,
        } => Box::new(TerrainScorchFXNugget {
            scorch: *scorch_type as i32,
            radius: *radius,
        }),
        Rule::ParticleSystem {
            name,
            count,
            offset,
            radius,
            height,
            initial_delay,
            rotate_x,
            rotate_y,
            rotate_z,
            orient_to_object,
            ricochet,
            attach_to_object,
            create_at_ground_height,
            use_callers_radius,
        } => Box::new(ParticleSystemWrapper {
            nugget: ParticleSystemFXNugget {
                template_name: name.as_str().into(),
                count: *count,
                offset: vector(*offset),
                radius: random(radius),
                height: random(height),
                delay: random(initial_delay),
                rotate_x: *rotate_x,
                rotate_y: *rotate_y,
                rotate_z: *rotate_z,
                orient_to_object: *orient_to_object,
                ricochet: *ricochet,
                attach_to_object: *attach_to_object,
                create_at_ground_height: *create_at_ground_height,
                use_callers_radius: *use_callers_radius,
            },
        }),
        Rule::FXListAtBonePos {
            fx_name,
            bone_name,
            orient_to_bone,
        } => Box::new(FXListAtBonePosFXNugget {
            fx_name: fx_name.as_str().into(),
            bone_name: bone_name.as_str().into(),
            orient_to_bone: *orient_to_bone,
        }),
    }
}
