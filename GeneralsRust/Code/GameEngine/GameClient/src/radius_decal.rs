//! Radius decal rendering helpers.
//!
//! Port of `GameClient/RadiusDecal.cpp` using a lightweight projected shadow manager.

use crate::effects::decals::DecalRenderItem;
use game_engine::common::game_lod;

use game_engine::common::ini::{FieldParse, INI, INIError, INIResult};
use game_engine::common::system::Coord3D;
use game_engine::common::ascii_string::AsciiString;
use generals_game_domain::primitives::{Bool, LOGICFRAMES_PER_SECOND, Real, UnsignedInt};
use game_engine::common::thing::radius_decal_data::{
    SHADOW_ADDITIVE_DECAL, SHADOW_ALPHA_DECAL, SHADOW_NAMES,
};
use gamelogic::helpers::{ClientPlayerStatusPort, PlayerOwnershipFacts, TheGameLogic};
use gamelogic::player::{Player, ThePlayerList};
use glam::Vec3;
use parking_lot::Mutex;
use std::sync::{Arc, RwLock as StdRwLock};

fn real_to_int(value: Real) -> i32 {
    value.trunc() as i32
}

/// C++ `GameMakeColor` (`Color.h:37-39`): `(A << 24) | (R << 16) | (G << 8) | B`.
fn game_make_color(color: generals_game_domain::primitives::Color) -> u32 {
    ((color.a as u32) << 24) | ((color.r as u32) << 16) | ((color.g as u32) << 8) | (color.b as u32)
}

fn argb_u32_to_rgba(color: u32, opacity: Real) -> [f32; 4] {
    [
        ((color >> 16) & 0xFF) as f32 / 255.0,
        ((color >> 8) & 0xFF) as f32 / 255.0,
        (color & 0xFF) as f32 / 255.0,
        opacity,
    ]
}

#[derive(Debug, Clone)]
pub struct ShadowTypeInfo {
    pub allow_updates: Bool,
    pub allow_world_align: Bool,
    pub shadow_type: u32,
    pub shadow_name: AsciiString,
    pub size_x: Real,
    pub size_y: Real,
    pub offset_x: Real,
    pub offset_y: Real,
}

#[derive(Debug, Clone)]
pub struct ShadowDecal {
    info: ShadowTypeInfo,
    angle: Real,
    color: u32,
    additive_diffuse: u32,
    position: Coord3D,
    /// C++ `W3DProjectedShadow.cpp:821`: non-ground bridge/layer height clamp.
    layer_height: Option<Real>,
    /// C++ `m_decalOffsetU/V` = offset * (1/size).
    uv_offset: (Real, Real),
    opacity: i32,
    active: Bool,
    /// C++ `addShadow` / `m_shadowList` blob, not `addDecal` / `m_decalList`.
    is_unit_blob: bool,
}

impl ShadowDecal {
    fn new(info: ShadowTypeInfo) -> Self {
        Self {
            info,
            angle: 0.0,
            color: 0xFFFF_FFFF,
            additive_diffuse: 0xFFFF_FFFF,
            position: Coord3D::new(0.0, 0.0, 0.0),
            layer_height: None,
            uv_offset: (0.0, 0.0),
            opacity: 255,
            active: true,
            is_unit_blob: false,
        }
    }

    fn set_angle(&mut self, angle: Real) {
        self.angle = angle;
    }

    fn set_color(&mut self, color: u32) {
        self.color = color;
        self.update_additive_diffuse();
    }

    fn set_position(&mut self, x: Real, y: Real, z: Real) {
        self.position = Coord3D::new(x, y, z);
    }

    fn set_layer_height(&mut self, layer_height: Option<Real>) {
        self.layer_height = layer_height;
    }

    fn set_size(&mut self, x: Real, y: Real) {
        self.info.size_x = x;
        self.info.size_y = y;
    }
    fn set_opacity(&mut self, opacity: i32) {
        self.opacity = opacity;
        self.update_additive_diffuse();
    }

    fn update_additive_diffuse(&mut self) {
        if self.info.shadow_type == SHADOW_ADDITIVE_DECAL {
            // Shadow.h shifts to read each component, then ORs the scaled
            // bytes without restoring their channel positions.
            let opacity = self.opacity.clamp(0, 255) as f32 / 255.0;
            let blue = real_to_int((self.color & 0xff) as f32 * opacity);
            let green = real_to_int(((self.color >> 8) & 0xff) as f32 * opacity);
            let red = real_to_int(((self.color >> 16) & 0xff) as f32 * opacity);
            self.additive_diffuse = (blue | green | red) as u32;
        }
    }

    fn release(&mut self) {
        self.active = false;
    }
}

#[derive(Clone, Debug)]
pub struct ShadowHandle(Arc<Mutex<ShadowDecal>>);

/// One completed terrain decal for the receiving presentation frame.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTerrainDecalSpec {
    pub texture: String,
    pub radius: Real,
    pub position: [Real; 3],
    pub color: [u8; 3],
    pub opacity: Real,
}

impl LiveTerrainDecalSpec {
    pub(crate) fn into_render_item(self) -> Option<DecalRenderItem> {
        let Self {
            texture,
            radius,
            position,
            color,
            opacity,
        } = self;
        let size = (radius * 2.0).max(0.0);
        let opacity = real_to_int(opacity.clamp(0.0, 1.0) * 255.0) as f32 / 255.0;
        if texture.is_empty() || size <= 0.0 || opacity <= 0.0 {
            return None;
        }
        let color = u32::from_be_bytes([0, color[0], color[1], color[2]]);
        // addDecal derives its UV offset from zero authored offset and 1/size.
        let uv_offset = 0.0 * (1.0 / size);
        Some(DecalRenderItem {
            position: Vec3::from_array(position),
            size,
            size_x: size,
            size_y: size,
            rotation: 0.0,
            color: argb_u32_to_rgba(color, opacity),
            texture_name: texture,
            shadow_type: SHADOW_ALPHA_DECAL,
            uv_offset: [uv_offset; 2],
            layer_height: None,
        })
    }
}

impl ShadowHandle {
    pub fn set_angle(&self, angle: Real) {
        self.0.lock().set_angle(angle);
    }

    pub fn set_color(&self, color: u32) {
        self.0.lock().set_color(color);
    }

    pub fn set_position(&self, x: Real, y: Real, z: Real) {
        self.0.lock().set_position(x, y, z);
    }

    pub fn set_layer_height(&self, layer_height: Option<Real>) {
        self.0.lock().set_layer_height(layer_height);
    }

    pub fn set_opacity(&self, opacity: i32) {
        self.0.lock().set_opacity(opacity);
    }

    pub fn set_size(&self, x: Real, y: Real) {
        self.0.lock().set_size(x, y);
    }

    pub fn release(&self) {
        self.0.lock().release();
    }
}

#[derive(Debug, Default)]
pub struct ProjectedShadowManager {
    /// C++ `W3DProjectedShadowManager::m_shadowList` (unit shadows via `addShadow`).
    shadows: Vec<ShadowHandle>,
    /// C++ `W3DProjectedShadowManager::m_decalList` (terrain/radius decals via `addDecal`).
    decals: Vec<ShadowHandle>,
}

impl ProjectedShadowManager {
    pub fn new() -> Self {
        Self {
            shadows: Vec::new(),
            decals: Vec::new(),
        }
    }

    pub fn add_decal(&mut self, info: &ShadowTypeInfo) -> Option<ShadowHandle> {
        self.insert_projected(info, false)
    }

    /// C++ `W3DProjectedShadowManager::addShadow` (`W3DProjectedShadow.cpp:1723`).
    /// Returns None when `!TheGlobalData->m_useShadowDecals`.
    pub fn add_shadow(&mut self, info: &ShadowTypeInfo) -> Option<ShadowHandle> {
        if !game_lod::use_shadow_decals() {
            return None;
        }
        self.insert_projected(info, true)
    }

    fn insert_projected(
        &mut self,
        info: &ShadowTypeInfo,
        is_unit_blob: bool,
    ) -> Option<ShadowHandle> {
        if info.shadow_name.is_empty() || info.size_x <= 0.0 || info.size_y <= 0.0 {
            return None;
        }

        let mut decal = ShadowDecal::new(info.clone());
        let oow_x = if info.size_x == 0.0 {
            0.0
        } else {
            1.0 / info.size_x
        };
        let oow_y = if info.size_y == 0.0 {
            0.0
        } else {
            1.0 / info.size_y
        };
        // `addDecal` is `+offset/size`. `addShadow` inverts the size, so X flips.
        decal.uv_offset = if is_unit_blob {
            (-info.offset_x * oow_x, info.offset_y * oow_y)
        } else {
            (info.offset_x * oow_x, info.offset_y * oow_y)
        };
        decal.is_unit_blob = is_unit_blob;
        let handle = ShadowHandle(Arc::new(Mutex::new(decal)));
        // C++ W3DProjectedShadow.cpp:1531-1553, :1670-1689, :1868-1887:
        // insert ahead of the first existing entry with the same texture, or at
        // the head of the list (`m_shadowList` for blobs, `m_decalList` for decals).
        let list = if is_unit_blob {
            &mut self.shadows
        } else {
            &mut self.decals
        };
        let insert_at = list
            .iter()
            .position(|existing| {
                existing
                    .0
                    .lock()
                    .info
                    .shadow_name
                    .as_str()
                    .eq_ignore_ascii_case(info.shadow_name.as_str())
            })
            .unwrap_or(0);
        list.insert(insert_at, handle.clone());
        Some(handle)
    }

    /// Invalidate resources on this receiving client reset/drop, including
    /// outstanding module handles, before releasing manager storage.
    pub fn clear(&mut self) {
        for handle in &self.shadows {
            handle.release();
        }
        self.shadows.clear();
        for handle in &self.decals {
            handle.release();
        }
        self.decals.clear();
    }

    pub fn cleanup(&mut self) {
        self.shadows.retain(|handle| handle.0.lock().active);
        self.decals.retain(|handle| handle.0.lock().active);
    }

    /// Convert stored projected decals into the live GPU decal items.
    ///
    /// C++ `W3DProjectedShadowManager::queueDecal` / `flushDecals` issues these
    /// as textured projected decals. The live wgpu path reuses
    /// `ParticleRenderer::render_decals`.
    ///
    /// C++ `renderShadows` (`W3DProjectedShadow.cpp:1303-1451`) draws
    /// `m_shadowList` first (only when `m_useShadowDecals`), then `m_decalList`
    /// ungated.
    pub fn collect_render_items(&self) -> Vec<DecalRenderItem> {
        self.collect_render_items_with_policy(game_lod::use_shadow_decals())
    }

    fn collect_list_items(list: &[ShadowHandle], items: &mut Vec<DecalRenderItem>) {
        for handle in list {
            let decal = handle.0.lock();
            if !decal.active {
                continue;
            }
            let opacity = decal.opacity.clamp(0, 255) as f32 / 255.0;
            if opacity <= 0.0 {
                continue;
            }
            let size_x = decal.info.size_x.max(0.0);
            let size_y = decal.info.size_y.max(0.0);
            let size = size_x.max(size_y);
            if size <= 0.0 {
                continue;
            }
            items.push(DecalRenderItem {
                position: Vec3::new(decal.position.x, decal.position.y, decal.position.z),
                size,
                size_x,
                size_y,
                rotation: decal.angle,
                color: if decal.info.shadow_type == SHADOW_ADDITIVE_DECAL {
                    let diffuse = decal.additive_diffuse;
                    argb_u32_to_rgba(diffuse, (diffuse >> 24) as f32 / 255.0)
                } else {
                    argb_u32_to_rgba(decal.color, opacity)
                },
                texture_name: decal.info.shadow_name.as_str().to_string(),
                shadow_type: decal.info.shadow_type,
                uv_offset: [decal.uv_offset.0, decal.uv_offset.1],
                layer_height: decal.layer_height,
            });
        }
    }

    pub fn collect_render_items_with_policy(&self, blobs_on: bool) -> Vec<DecalRenderItem> {
        let mut items = Vec::new();
        if blobs_on {
            Self::collect_list_items(&self.shadows, &mut items);
        }
        Self::collect_list_items(&self.decals, &mut items);
        items
    }
}

fn ensure_leftover_projected_hooks() {
    let _ = gamelogic::common::register_projected_radius_decal_hooks(
        gamelogic::common::ProjectedRadiusDecalHooks {
            add_decal: leftover_add_decal,
            set_position: leftover_set_position,
            set_opacity: leftover_set_opacity,
            set_color: leftover_set_color,
            release: leftover_release,
        },
    );
}

fn leftover_add_decal(
    texture: &str,
    radius: f32,
    x: f32,
    y: f32,
    z: f32,
    color_argb: u32,
    opacity: f32,
    shadow_type: u32,
) -> Option<u64> {
    ensure_leftover_projected_hooks();
    crate::core::game_client::with_projected_decals_mut(|decals| {
        decals.leftover_add_with_shadow_type(texture, radius, x, y, z, color_argb, opacity, shadow_type)
    })
    .flatten()
}

fn leftover_set_position(id: u64, x: f32, y: f32, z: f32) {
    let _ = crate::core::game_client::with_projected_decals_mut(|decals| {
        decals.leftover_set_position(id, x, y, z);
    });
}

fn leftover_set_opacity(id: u64, opacity: f32) {
    let _ = crate::core::game_client::with_projected_decals_mut(|decals| {
        decals.leftover_set_opacity(id, opacity);
    });
}

fn leftover_set_color(id: u64, color_argb: u32) {
    let _ = crate::core::game_client::with_projected_decals_mut(|decals| {
        decals.leftover_set_color(id, color_argb);
    });
}

fn leftover_release(id: u64) {
    let _ = crate::core::game_client::with_projected_decals_mut(|decals| {
        decals.leftover_release(id);
    });
}

/// Borrow the receiving client's projected-shadow manager mutably.
pub fn with_projected_shadow_manager_mut<R>(
    f: impl FnOnce(&mut ProjectedShadowManager) -> R,
) -> Option<R> {
    ensure_leftover_projected_hooks();
    crate::core::game_client::with_projected_decals_mut(|decals| f(&mut decals.manager))
}

/// Borrow the receiving client's projected-shadow manager immutably.
pub fn with_projected_shadow_manager<R>(
    f: impl FnOnce(&ProjectedShadowManager) -> R,
) -> Option<R> {
    ensure_leftover_projected_hooks();
    crate::core::game_client::with_projected_decals_mut(|decals| f(&decals.manager))
}

/// C++ `RadiusDecalTemplate::createRadiusDecal` (`RadiusDecal.cpp:53-66`):
/// `TheProjectedShadowManager->addDecal` then setAngle/setColor/setPosition.
/// Live host delivery rings must land here so `forward_render` flushDecals
/// (`collect_render_items`) can draw strike rings.
pub fn enqueue_delivery_decal(
    texture: &str,
    radius: Real,
    x: Real,
    y: Real,
    z: Real,
    color_rgb: [u8; 3],
    opacity: Real,
) -> Option<ShadowHandle> {
    let color =
        ((color_rgb[0] as u32) << 16) | ((color_rgb[1] as u32) << 8) | (color_rgb[2] as u32);
    enqueue_delivery_decal_argb(texture, radius, x, y, z, color, opacity)
}

pub fn enqueue_delivery_decal_argb(
    texture: &str,
    radius: Real,
    x: Real,
    y: Real,
    z: Real,
    color: u32,
    opacity: Real,
) -> Option<ShadowHandle> {
    if texture.is_empty() || radius <= 0.0 {
        return None;
    }
    ensure_leftover_projected_hooks();
    with_projected_shadow_manager_mut(|manager| {
        enqueue_delivery_decal_argb_with_owner(
            manager, texture, radius, x, y, z, color, opacity,
        )
    })
    .flatten()
}

/// Same original addDecal kernel with an explicitly borrowed resource owner.
pub fn enqueue_delivery_decal_argb_with_owner(
    manager: &mut ProjectedShadowManager,
    texture: &str,
    radius: Real,
    x: Real,
    y: Real,
    z: Real,
    color: u32,
    opacity: Real,
) -> Option<ShadowHandle> {
    enqueue_delivery_decal_argb_with_owner_and_type(
        manager,
        texture,
        radius,
        x,
        y,
        z,
        color,
        opacity,
        SHADOW_ALPHA_DECAL,
    )
}

/// Same original addDecal kernel carrying C++ `RadiusDecal.cpp:57` `m_shadowType`.
pub fn enqueue_delivery_decal_argb_with_owner_and_type(
    manager: &mut ProjectedShadowManager,
    texture: &str,
    radius: Real,
    x: Real,
    y: Real,
    z: Real,
    color: u32,
    opacity: Real,
    shadow_type: u32,
) -> Option<ShadowHandle> {
    if texture.is_empty() || radius <= 0.0 {
        return None;
    }
    let resolved_type = if shadow_type == 0 {
        SHADOW_ALPHA_DECAL
    } else {
        shadow_type
    };
    let info = ShadowTypeInfo {
        allow_updates: false,
        allow_world_align: true,
        shadow_type: resolved_type,
        shadow_name: AsciiString::from(texture),
        size_x: radius * 2.0,
        size_y: radius * 2.0,
        offset_x: 0.0,
        offset_y: 0.0,
    };
    let handle = manager.add_decal(&info)?;
    handle.set_angle(0.0);
    handle.set_color(color);
    handle.set_position(x, y, z);
    handle.set_opacity(real_to_int(opacity.clamp(0.0, 1.0) * 255.0));
    Some(handle)
}

/// Template for radius decals (mirrors GameClient/RadiusDecalTemplate).
#[derive(Debug, Clone)]
pub struct RadiusDecalTemplate {
    name: AsciiString,
    shadow_type: u32,
    min_opacity: Real,
    max_opacity: Real,
    opacity_throb_time: UnsignedInt,
    color: u32,
    only_visible_to_owning_player: Bool,
}

impl Default for RadiusDecalTemplate {
    fn default() -> Self {
        Self {
            name: AsciiString::TheEmptyString(),
            shadow_type: SHADOW_ALPHA_DECAL,
            min_opacity: 1.0,
            max_opacity: 1.0,
            opacity_throb_time: LOGICFRAMES_PER_SECOND,
            color: 0,
            only_visible_to_owning_player: true,
        }
    }
}

impl RadiusDecalTemplate {
    pub fn valid(&self) -> Bool {
        self.name.is_not_empty()
    }

    pub fn set_texture(&mut self, name: &str) {
        self.name.set(name);
    }

    pub fn with_texture(name: &str) -> Self {
        let mut template = Self::default();
        template.set_texture(name);
        template
    }

    pub fn min_opacity(&self) -> Real {
        self.min_opacity
    }

    pub fn max_opacity(&self) -> Real {
        self.max_opacity
    }

    pub fn opacity_throb_time(&self) -> UnsignedInt {
        self.opacity_throb_time
    }

    pub fn color(&self) -> u32 {
        self.color
    }

    /// C++ `parseRadiusDecalTemplate` retail InGameUI.ini *RadiusCursor throb peel.
    pub fn apply_retail_radius_cursor_parse(&mut self) {
        let mut ini = INI::new();
        let _ = parse_opacity_min(&mut ini, self, &["25%"]);
        let _ = parse_opacity_max(&mut ini, self, &["50%"]);
        let _ = parse_opacity_throb_time(&mut ini, self, &["500"]);
    }

    pub fn from_radius_cursor_texture(texture: &str) -> Self {
        if texture.is_empty() {
            return Self::default();
        }
        let mut template = Self::with_texture(texture);
        template.apply_retail_radius_cursor_parse();
        template
    }

    /// Ownerless compatibility entry point mirroring the C++ `Player*` API.
    /// Production radius cursors use [`create_radius_decal_with_facts`]; this
    /// adapter freezes the live owner immediately and keeps the documented
    /// active-roster color fallback for detached harness players.
    pub fn create_radius_decal(
        &self,
        pos: &Coord3D,
        radius: Real,
        owning_player: Option<Arc<StdRwLock<Player>>>,
        result: &mut RadiusDecal,
    ) {
        self.create_radius_decal_with_port(pos, radius, owning_player, None, result);
    }

    /// Ownerless/world-pinned adapter retained for compatibility harnesses.
    /// It freezes the legacy live-player input before delegating to the frozen
    /// creation path; production callers should construct facts through the
    /// exact-world radius-cursor port instead.
    pub fn create_radius_decal_with_port(
        &self,
        pos: &Coord3D,
        radius: Real,
        owning_player: Option<Arc<StdRwLock<Player>>>,
        player_port: Option<&ClientPlayerStatusPort>,
        result: &mut RadiusDecal,
    ) {
        let owner_facts = owning_player
            .as_ref()
            .and_then(|owner| legacy_owner_facts(owner, player_port));
        let local_index = if let Some(port) = player_port {
            port.local_player_index()
        } else {
            ThePlayerList()
                .read()
                .ok()
                .map(|list| list.get_local_player_index())
        };
        self.create_radius_decal_with_facts(pos, radius, owner_facts, local_index, result);
    }

    /// Create the decal from facts frozen at this creation call.
    ///
    /// This is the complete production input surface of C++
    /// `RadiusDecalTemplate::createRadiusDecal`: owner index for the visibility
    /// comparison and owner color when the template color is zero. Neither fact
    /// is re-read later, and no mutable gameplay object crosses this boundary.
    pub fn create_radius_decal_with_facts(
        &self,
        pos: &Coord3D,
        radius: Real,
        owner_facts: Option<PlayerOwnershipFacts>,
        local_index: Option<generals_game_domain::primitives::PlayerIndex>,
        result: &mut RadiusDecal,
    ) {
        result.clear();

        let Some(owner) = owner_facts else {
            log::error!("RadiusDecalTemplate::create_radius_decal requires owning player");
            return;
        };

        if self.name.is_empty() || radius <= 0.0 {
            return;
        }

        result.empty = false;

        let owner_index = Some(owner.player_index);

        let allow_decal = if self.only_visible_to_owning_player {
            matches!((local_index, owner_index), (Some(local), Some(owner)) if local == owner)
        } else {
            true
        };

        if allow_decal {
            let decal_info = ShadowTypeInfo {
                allow_updates: false,
                allow_world_align: true,
                shadow_type: self.shadow_type,
                shadow_name: self.name.clone(),
                size_x: radius * 2.0,
                size_y: radius * 2.0,
                offset_x: 0.0,
                offset_y: 0.0,
            };

            let decal = with_projected_shadow_manager_mut(|manager| {
                manager.add_decal(&decal_info)
            })
            .flatten();

            if let Some(handle) = decal {
                handle.set_angle(0.0);
                let color = if self.color == 0 {
                    game_make_color(owner.player_color)
                } else {
                    self.color
                };
                handle.set_color(color);
                handle.set_position(pos.x, pos.y, pos.z);
                result.decal = Some(handle);
                result.template = Some(self.clone());
            } else {
                log::error!(
                    "RadiusDecalTemplate: unable to add decal {}",
                    self.name.as_str()
                );
            }
        }
    }

    pub fn parse_radius_decal_template(
        ini: &mut INI,
        template: &mut RadiusDecalTemplate,
    ) -> INIResult<()> {
        ini.init_from_ini_with_fields(template, RADIUS_DECAL_FIELD_PARSE_TABLE)
    }
}

fn legacy_owner_facts(
    owner: &Arc<StdRwLock<Player>>,
    player_port: Option<&ClientPlayerStatusPort>,
) -> Option<PlayerOwnershipFacts> {
    let player = owner.read().ok()?;
    let mut color = player.get_player_color();
    if color.r == 0 && color.g == 0 && color.b == 0 && color.a == 0 {
        color = if let Some(port) = player_port {
            port.player_color(player.get_player_index())
                .unwrap_or(color)
        } else {
            ThePlayerList()
                .read()
                .ok()
                .and_then(|list| list.get_player(player.get_player_index()).cloned())
                .and_then(|real| real.read().ok().map(|p| p.get_player_color()))
                .unwrap_or(color)
        };
    }
    Some(PlayerOwnershipFacts {
        player_index: player.get_player_index(),
        player_color: color,
    })
}

fn parse_texture(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    template.name = AsciiString::from(&INI::parse_ascii_string(token)?);
    Ok(())
}

fn parse_style(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    template.shadow_type = INI::parse_bit_string_32(tokens, &SHADOW_NAMES)?;
    Ok(())
}

fn parse_opacity_min(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    template.min_opacity = INI::parse_percent_to_real(token)?;
    Ok(())
}

fn parse_opacity_max(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    template.max_opacity = INI::parse_percent_to_real(token)?;
    Ok(())
}

fn parse_opacity_throb_time(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    template.opacity_throb_time = INI::parse_duration_unsigned_int(token)?;
    Ok(())
}

fn parse_color(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    template.color = parse_color_int_tokens(tokens)?;
    Ok(())
}

/// C++ `INI::parseColorInt` / `GameMakeColor` (`R:G:B:[A:]` → ARGB).
fn parse_color_int_tokens(tokens: &[&str]) -> INIResult<u32> {
    if tokens.len() == 1 {
        if let Ok(value) = tokens[0].parse::<u32>() {
            return Ok(value);
        }
    }

    let mut r = None;
    let mut g = None;
    let mut b = None;
    let mut a = None;
    let mut i = 0;
    while i < tokens.len() {
        let token = tokens[i];
        let (key, value) = if let Some((left, right)) = token.split_once(':') {
            if right.is_empty() {
                i += 1;
                if i >= tokens.len() {
                    return Err(INIError::InvalidData);
                }
                (left, tokens[i])
            } else {
                (left, right)
            }
        } else {
            i += 1;
            if i >= tokens.len() {
                return Err(INIError::InvalidData);
            }
            (token, tokens[i])
        };
        let value: i32 = value.parse().map_err(|_| INIError::InvalidData)?;
        if !(0..=255).contains(&value) {
            return Err(INIError::InvalidData);
        }
        match key.to_ascii_uppercase().as_str() {
            "R" => r = Some(value as u8),
            "G" => g = Some(value as u8),
            "B" => b = Some(value as u8),
            "A" => a = Some(value as u8),
            _ => {}
        }
        i += 1;
    }
    let r = r.ok_or(INIError::InvalidData)?;
    let g = g.ok_or(INIError::InvalidData)?;
    let b = b.ok_or(INIError::InvalidData)?;
    let a = a.unwrap_or(255);
    Ok(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
}

fn parse_only_visible_to_owner(
    _ini: &mut INI,
    template: &mut RadiusDecalTemplate,
    tokens: &[&str],
) -> INIResult<()> {
    let token = tokens.first().ok_or(INIError::InvalidData)?;
    template.only_visible_to_owning_player = INI::parse_bool(token)?;
    Ok(())
}

const RADIUS_DECAL_FIELD_PARSE_TABLE: &[FieldParse<RadiusDecalTemplate>] = &[
    FieldParse {
        token: "Texture",
        parse: parse_texture,
    },
    FieldParse {
        token: "Style",
        parse: parse_style,
    },
    FieldParse {
        token: "OpacityMin",
        parse: parse_opacity_min,
    },
    FieldParse {
        token: "OpacityMax",
        parse: parse_opacity_max,
    },
    FieldParse {
        token: "OpacityThrobTime",
        parse: parse_opacity_throb_time,
    },
    FieldParse {
        token: "Color",
        parse: parse_color,
    },
    FieldParse {
        token: "OnlyVisibleToOwningPlayer",
        parse: parse_only_visible_to_owner,
    },
];

#[derive(Debug, Default, Clone)]
pub struct RadiusDecal {
    template: Option<RadiusDecalTemplate>,
    decal: Option<ShadowHandle>,
    empty: Bool,
}

impl RadiusDecal {
    pub fn new() -> Self {
        Self {
            template: None,
            decal: None,
            empty: true,
        }
    }

    pub fn is_empty(&self) -> Bool {
        self.empty
    }

    pub fn clear(&mut self) {
        self.template = None;
        if let Some(decal) = &self.decal {
            decal.release();
        }
        self.decal = None;
        self.empty = true;
    }

    pub fn update(&mut self) {
        let (Some(template), Some(decal)) = (self.template.as_ref(), self.decal.as_ref()) else {
            return;
        };

        if template.opacity_throb_time == 0 {
            return;
        }

        let now = TheGameLogic::get_frame();
        let theta = (2.0 * std::f32::consts::PI)
            * ((now % template.opacity_throb_time) as f32 / template.opacity_throb_time as f32);
        let percent = 0.5 * (theta.sin() + 1.0);
        let opac = if TheGameLogic::get_draw_icon_ui() {
            real_to_int(
                (template.min_opacity + percent * (template.max_opacity - template.min_opacity))
                    * 255.0,
            )
        } else {
            0
        };
        decal.set_opacity(opac);
    }

    pub fn set_opacity(&mut self, opacity: Real) {
        if let Some(decal) = &self.decal {
            decal.set_opacity(real_to_int(255.0 * opacity));
        }
    }

    pub fn set_position(&mut self, pos: &Coord3D) {
        if let Some(decal) = &self.decal {
            decal.set_position(pos.x, pos.y, pos.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_shadow_handle() -> ShadowHandle {
        ShadowHandle(Arc::new(Mutex::new(ShadowDecal::new(ShadowTypeInfo {
            allow_updates: false,
            allow_world_align: true,
            shadow_type: SHADOW_ALPHA_DECAL,
            shadow_name: AsciiString::from("test"),
            size_x: 1.0,
            size_y: 1.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }))))
    }

    #[test]
    fn set_opacity_truncates_like_cpp_real_to_int() {
        crate::test_support::ensure_ambient_host();
        let handle = test_shadow_handle();
        let mut radius_decal = RadiusDecal {
            template: None,
            decal: Some(handle.clone()),
            empty: false,
        };

        radius_decal.set_opacity(0.5);
        assert_eq!(handle.0.lock().opacity, 127);

        radius_decal.set_opacity(0.999);
        assert_eq!(handle.0.lock().opacity, 254);
    }

    #[test]
    fn real_to_int_truncates_toward_zero() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(real_to_int(127.9), 127);
        assert_eq!(real_to_int(-127.9), -127);
    }

    #[test]
    fn radius_decal_player_facts_use_the_bound_world_with_a_foreign_world_active() {
        crate::test_support::ensure_ambient_host();
        use gamelogic::system::engine_stores::{new_world_services, with_world_services};

        let owner_world = new_world_services();
        let foreign_world = new_world_services();
        let owner_color = generals_game_domain::primitives::Color::new(0x12, 0x34, 0x56, 0xFF);
        let foreign_color = generals_game_domain::primitives::Color::new(0xFE, 0xDC, 0xBA, 0xFF);

        for (world, color, local_index) in [
            (&owner_world, owner_color, 1),
            (&foreign_world, foreign_color, 2),
        ] {
            let mut roster_player = gamelogic::player::Player::new_for_world(1, world);
            roster_player.set_colors(color, color);
            let mut roster = world.players().write().unwrap();
            roster.add_player(Arc::new(StdRwLock::new(roster_player)));
            roster.set_local_player_index(local_index);
        }

        let detached_controller = Arc::new(StdRwLock::new(
            gamelogic::player::Player::new_for_world(1, &owner_world),
        ));
        let port = gamelogic::helpers::ClientVisualHandle::new(Arc::clone(&owner_world))
            .player_status_port();
        let template = RadiusDecalTemplate::with_texture("EXOwnerPlayerColor");
        let mut result = RadiusDecal::default();

        with_world_services(&foreign_world, || {
            template.create_radius_decal_with_port(
                &Coord3D::new(1.0, 2.0, 3.0),
                10.0,
                Some(detached_controller),
                Some(&port),
                &mut result,
            );
        });

        let decal = result
            .decal
            .as_ref()
            .expect("owner-world local index must admit the decal while foreign world is active");
        assert_eq!(decal.0.lock().color, 0xFF12_3456);
        decal.release();

        foreign_world
            .players()
            .write()
            .unwrap()
            .set_local_player_index(1);
        let detached_controller = Arc::new(StdRwLock::new(
            gamelogic::player::Player::new_for_world(1, &owner_world),
        ));
        let mut result = RadiusDecal::default();
        with_world_services(&foreign_world, || {
            template.create_radius_decal_with_port(
                &Coord3D::new(1.0, 2.0, 3.0),
                10.0,
                Some(detached_controller),
                Some(&port),
                &mut result,
            );
        });
        let decal = result
            .decal
            .as_ref()
            .expect("matching local indices must admit the decal");
        assert_eq!(decal.0.lock().color, 0xFF12_3456);
        decal.release();
    }

    #[test]
    fn create_radius_decal_uses_only_the_frozen_facts_supplied_at_creation() {
        crate::test_support::ensure_ambient_host();
        let template = RadiusDecalTemplate::with_texture("EXFrozenPlayerFacts");
        let owner_facts = PlayerOwnershipFacts {
            player_index: 1,
            player_color: generals_game_domain::primitives::Color::new(0x21, 0x43, 0x65, 0xFF),
        };

        let mut hidden = RadiusDecal::default();
        template.create_radius_decal_with_facts(
            &Coord3D::new(0.0, 0.0, 0.0),
            10.0,
            Some(owner_facts),
            Some(2),
            &mut hidden,
        );
        assert!(
            hidden.decal.is_none(),
            "the explicit frozen local index must control visibility"
        );

        let mut visible = RadiusDecal::default();
        template.create_radius_decal_with_facts(
            &Coord3D::new(1.0, 2.0, 3.0),
            10.0,
            Some(owner_facts),
            Some(1),
            &mut visible,
        );
        let decal = visible.decal.as_ref().expect("matching frozen indices");
        assert_eq!(decal.0.lock().color, 0xFF21_4365);
        decal.release();
    }

    #[test]
    fn clearing_radius_decal_releases_its_projected_shadow() {
        crate::test_support::ensure_ambient_host();
        let handle = test_shadow_handle();
        let mut radius_decal = RadiusDecal {
            template: Some(RadiusDecalTemplate::default()),
            decal: Some(handle.clone()),
            empty: false,
        };
        radius_decal.clear();
        assert!(radius_decal.empty);
        assert!(radius_decal.template.is_none());
        assert!(radius_decal.decal.is_none());
        assert!(!handle.0.lock().active);
    }

    /// C++ `W3DProjectedShadowManager::queueDecal`/`flushDecals` emits the
    /// stored ShadowHandle as a projected decal. Live path must produce a
    /// `DecalRenderItem` so `ParticleRenderer::render_decals` can draw it.
    #[test]
    fn projected_shadow_manager_collects_active_radius_decals() {
        crate::test_support::ensure_ambient_host();
        let mut manager = ProjectedShadowManager::new();
        let info = ShadowTypeInfo {
            allow_updates: false,
            allow_world_align: true,
            shadow_type: SHADOW_ALPHA_DECAL,
            shadow_name: AsciiString::from("EXScudStorm"),
            size_x: 80.0,
            size_y: 80.0,
            offset_x: 0.0,
            offset_y: 0.0,
        };
        let handle = manager.add_decal(&info).expect("valid decal");
        handle.set_position(10.0, 20.0, 3.0);
        handle.set_color(0x00FF_3300);
        handle.set_opacity(128);
        handle.set_angle(0.5);

        let items = manager.collect_render_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].position, Vec3::new(10.0, 20.0, 3.0));
        assert_eq!(items[0].size, 80.0);
        assert_eq!(items[0].size_x, 80.0);
        assert_eq!(items[0].size_y, 80.0);
        assert_eq!(items[0].texture_name, "EXScudStorm");
        assert_eq!(items[0].shadow_type, SHADOW_ALPHA_DECAL);
        assert!((items[0].rotation - 0.5).abs() < f32::EPSILON);
        assert!((items[0].color[0] - 1.0).abs() < 0.01);
        assert!((items[0].color[1] - 0.2).abs() < 0.01);
        assert!((items[0].color[3] - 128.0 / 255.0).abs() < 0.01);

        handle.release();
        assert!(manager.collect_render_items().is_empty());
    }

    /// C++ addShadow NULL + renderShadows skip when !m_useShadowDecals.
    /// addDecal radius/terrain items stay visible.
    #[test]
    fn add_shadow_and_blob_collect_none_when_use_shadow_decals_off() {
        crate::test_support::ensure_ambient_host();
        let prev = game_engine::common::global_data::read_safe()
            .map(|g| g.writable.use_shadow_decals)
            .unwrap_or(true);
        let restore = || {
            if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
                runtime.writable.use_shadow_decals = prev;
            }
        };

        let blob_info = ShadowTypeInfo {
            allow_updates: false,
            allow_world_align: true,
            shadow_type: game_engine::common::thing::radius_decal_data::SHADOW_DECAL,
            shadow_name: AsciiString::from("shadow"),
            size_x: 20.0,
            size_y: 20.0,
            offset_x: 0.0,
            offset_y: 0.0,
        };
        let ring_info = ShadowTypeInfo {
            allow_updates: false,
            allow_world_align: true,
            shadow_type: SHADOW_ALPHA_DECAL,
            shadow_name: AsciiString::from("SCCScudStorm_GLA"),
            size_x: 80.0,
            size_y: 80.0,
            offset_x: 0.0,
            offset_y: 0.0,
        };

        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = true;
        }
        let mut manager = ProjectedShadowManager::new();
        let blob = manager.add_shadow(&blob_info).expect("blob while 2D on");
        blob.set_position(1.0, 2.0, 3.0);
        let ring = manager.add_decal(&ring_info).expect("addDecal ungated");
        ring.set_position(9.0, 8.0, 7.0);
        assert_eq!(manager.collect_render_items().len(), 2);

        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = false;
        }
        assert!(
            manager.add_shadow(&blob_info).is_none(),
            "C++ addShadow returns NULL when !UseShadowDecals"
        );
        let still_ring = manager.add_decal(&ring_info);
        assert!(still_ring.is_some(), "addDecal stays ungated");
        if let Some(extra) = still_ring {
            extra.release();
        }
        let items = manager.collect_render_items();
        assert_eq!(items.len(), 1, "2D Shadows off hides unit blobs only");
        assert_eq!(items[0].texture_name, "SCCScudStorm_GLA");

        blob.release();
        ring.release();
        restore();
    }

    /// C++ RadiusDecal.cpp:61 addDecal — global manager must expose the ring
    /// to Display/forward_render collect_render_items.
    #[test]
    fn enqueue_delivery_decal_is_visible_to_collect_render_items() {
        crate::test_support::ensure_ambient_host();
        let handle = enqueue_delivery_decal(
            "SCCScudStorm_GLA",
            200.0,
            4242.5,
            3.0,
            4243.5,
            [33, 255, 67],
            0.25,
        )
        .expect("enqueue");
        let items = with_projected_shadow_manager(|m| m.collect_render_items()).unwrap_or_default();
        assert!(
            items.iter().any(|it| {
                (it.position.x - 4242.5).abs() < 0.01
                    && (it.position.y - 3.0).abs() < 0.01
                    && (it.position.z - 4243.5).abs() < 0.01
                    && (it.size - 400.0).abs() < 0.01
                    && (it.color[3] - 0.25).abs() < 0.02
            }),
            "forward_render collect_render_items must see delivery ring"
        );
        handle.release();
        let _ = with_projected_shadow_manager_mut(|m| m.cleanup());
        let items = with_projected_shadow_manager(|m| m.collect_render_items()).unwrap_or_default();
        assert!(!items.iter().any(|it| {
            (it.position.x - 4242.5).abs() < 0.01 && (it.position.z - 4243.5).abs() < 0.01
        }));
    }

    #[test]
    fn parse_color_int_uses_game_make_color_argb() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            parse_color_int_tokens(&["R:255", "G:0", "B:128", "A:64"]).unwrap(),
            0x40FF_0080
        );
        assert_eq!(
            parse_color_int_tokens(&["R:255", "G:0", "B:0"]).unwrap(),
            0xFFFF_0000
        );
    }

    #[test]
    fn retail_radius_cursor_parse_sets_throb() {
        crate::test_support::ensure_ambient_host();
        let template = RadiusDecalTemplate::from_radius_cursor_texture("SCCAttackDamageArea");
        assert!((template.min_opacity() - 0.25).abs() < f32::EPSILON);
        assert!((template.max_opacity() - 0.50).abs() < f32::EPSILON);
        assert_eq!(template.opacity_throb_time(), 15);
        assert_eq!(template.color(), 0);
    }

    #[test]
    fn game_make_color_packs_argb_not_abgr() {
        crate::test_support::ensure_ambient_host();
        let color = generals_game_domain::primitives::Color {
            r: 255,
            g: 0,
            b: 0,
            a: 255,
        };
        assert_eq!(game_make_color(color), 0xFFFF_0000);
        let rgba = argb_u32_to_rgba(game_make_color(color), 1.0);
        assert!((rgba[0] - 1.0).abs() < 0.01);
        assert!(rgba[1].abs() < 0.01);
        assert!(rgba[2].abs() < 0.01);
    }

    /// C++ W3DProjectedShadow.cpp:1312-1451, :1531-1553, :1868-1887:
    /// unit shadows (`m_shadowList`) render before decals (`m_decalList`), and
    /// within each list new entries insert ahead of the first same-texture entry
    /// or at the head of the list for a new texture.
    #[test]
    fn projected_shadow_manager_emits_two_lists_head_inserted_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let prev = game_engine::common::global_data::read_safe()
            .map(|g| g.writable.use_shadow_decals)
            .unwrap_or(true);
        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = true;
        }

        let make_info = |name: &str, shadow_type: u32| ShadowTypeInfo {
            allow_updates: false,
            allow_world_align: true,
            shadow_type,
            shadow_name: AsciiString::from(name),
            size_x: 10.0,
            size_y: 10.0,
            offset_x: 0.0,
            offset_y: 0.0,
        };

        let mut manager = ProjectedShadowManager::new();
        let decal_a1 = manager
            .add_decal(&make_info("TexA", SHADOW_ALPHA_DECAL))
            .expect("decal A1");
        decal_a1.set_position(1.0, 0.0, 0.0);

        let blob_1 = manager
            .add_shadow(&make_info(
                "BlobA",
                game_engine::common::thing::radius_decal_data::SHADOW_DECAL,
            ))
            .expect("blob 1");
        blob_1.set_position(10.0, 0.0, 0.0);
        blob_1.set_layer_height(Some(21.5));

        let decal_b1 = manager
            .add_decal(&make_info("TexB", SHADOW_ALPHA_DECAL))
            .expect("decal B1");
        decal_b1.set_position(2.0, 0.0, 0.0);

        let blob_2 = manager
            .add_shadow(&make_info(
                "BlobB",
                game_engine::common::thing::radius_decal_data::SHADOW_DECAL,
            ))
            .expect("blob 2");
        blob_2.set_position(20.0, 0.0, 0.0);

        let decal_a2 = manager
            .add_decal(&make_info("TexA", SHADOW_ALPHA_DECAL))
            .expect("decal A2");
        decal_a2.set_position(3.0, 0.0, 0.0);

        let items = manager.collect_render_items_with_policy(true);
        let order: Vec<(&str, f32)> = items
            .iter()
            .map(|item| (item.texture_name.as_str(), item.position.x))
            .collect();
        // Shadows first (newest-first: BlobB, BlobA), then decals (TexB, then TexA newest-first: 3.0 before 1.0).
        assert_eq!(
            order,
            vec![
                ("BlobB", 20.0),
                ("BlobA", 10.0),
                ("TexB", 2.0),
                ("TexA", 3.0),
                ("TexA", 1.0),
            ]
        );
        assert_eq!(items[1].layer_height, Some(21.5));
        assert_eq!(items[0].layer_height, None);

        if let Ok(mut runtime) = game_engine::common::global_data::write_safe() {
            runtime.writable.use_shadow_decals = prev;
        }
    }
}

#[cfg(test)]
mod receiving_radius_lifetime_tests {
    use super::*;

    #[test]
    fn receiving_client_drop_invalidates_only_its_outstanding_radius_handle() {
        crate::test_support::ensure_ambient_host();
        let mut source = crate::core::game_client::NativeDrawableWorld::default();
        let mut peer = crate::core::game_client::NativeDrawableWorld::default();
        let source_handle = source
            .borrow_native()
            .allocate_projected_radius("RadiusDrop", 20.0, [1.0, 2.0, 3.0], 0xffffffff, 1.0)
            .unwrap();
        let peer_handle = peer
            .borrow_native()
            .allocate_projected_radius("RadiusDrop", 20.0, [4.0, 5.0, 6.0], 0xffffffff, 1.0)
            .unwrap();
        assert!(source_handle.0.lock().active);
        assert!(peer_handle.0.lock().active);
        drop(source);
        assert!(!source_handle.0.lock().active);
        assert!(peer_handle.0.lock().active);
        assert_eq!(
            peer.borrow_native()
                .collect_projected_decal_items(false)
                .len(),
            1
        );
        peer.borrow_native()
            .try_clear_for_map_attempt(None)
            .unwrap();
        assert!(!peer_handle.0.lock().active);
    }

    #[test]
    fn projected_decals_two_threads_do_not_share_manager_state() {
        use std::sync::{Arc, Barrier};
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for thread_idx in 0..2 {
            let barrier = Arc::clone(&barrier);
            handles.push(std::thread::spawn(move || {
                // collect_render_items reads GameLOD via CommonServices; child
                // threads do not inherit the parent's install.
                crate::test_support::ensure_ambient_host();
                crate::core::game_client::reset_test_projected_decals();
                barrier.wait();
                let texture = if thread_idx == 0 { "ThreadA" } else { "ThreadB" };
                let handle = crate::radius_decal::enqueue_delivery_decal(
                    texture,
                    12.0,
                    thread_idx as f32,
                    0.0,
                    0.0,
                    [255, 0, 0],
                    1.0,
                )
                .expect("enqueue on per-thread owner");
                let items = crate::radius_decal::with_projected_shadow_manager(|m| {
                    m.collect_render_items()
                })
                .unwrap_or_default();
                assert_eq!(items.len(), 1, "thread {thread_idx} sees only its own decal");
                assert!(
                    items.iter().any(|item| item.texture_name.contains(texture)),
                    "thread {thread_idx} missing {texture} in {:?}",
                    items.iter().map(|i| i.texture_name.clone()).collect::<Vec<_>>()
                );
                handle.release();
                let _ = crate::radius_decal::with_projected_shadow_manager_mut(|m| m.cleanup());
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
    }
}
