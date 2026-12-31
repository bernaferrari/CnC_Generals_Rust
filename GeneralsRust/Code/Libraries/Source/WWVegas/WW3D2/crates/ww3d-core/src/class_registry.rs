//! Runtime class-ID registry used by WW3D.
//!
//! Owned [`ClassRegistry`] maps numeric class identifiers to RTTI metadata
//! without process-wide statics.

use crate::classid::{ClassID, RenderObjClassId};
use std::{collections::HashMap, fmt};

/// Class names for a single WW3D context. The numeric ID is the key.
#[derive(Default)]
pub struct ClassRegistry {
    names: std::sync::Mutex<HashMap<u32, &'static str>>,
}

impl ClassRegistry {
    pub fn new() -> Self {
        Self::default()
    }
}

const CLASSID_NAME_TABLE: &[(u32, &str)] = &[
    (ClassID::IndirectTextureClass as u32, "IndirectTextureClass"),
    (ClassID::VariableTextureClass as u32, "VariableTextureClass"),
    (ClassID::FileListTextureClass as u32, "FileListTextureClass"),
    (
        ClassID::ResizeableTextureInstanceClass as u32,
        "ResizeableTextureInstanceClass",
    ),
    (
        ClassID::AnimTextureInstanceClass as u32,
        "AnimTextureInstanceClass",
    ),
    (
        ClassID::ManualAnimTextureInstanceClass as u32,
        "ManualAnimTextureInstanceClass",
    ),
    (
        ClassID::TimeAnimTextureInstanceClass as u32,
        "TimeAnimTextureInstanceClass",
    ),
    (ClassID::PointGroupClass as u32, "PointGroupClass"),
    (ClassID::MeshModelClass as u32, "MeshModelClass"),
    (
        ClassID::CachedTextureFileClass as u32,
        "CachedTextureFileClass",
    ),
    (
        ClassID::StreamingTextureClass as u32,
        "StreamingTextureClass",
    ),
    (
        ClassID::StreamingTextureInstanceClass as u32,
        "StreamingTextureInstanceClass",
    ),
];

const RENDEROBJ_CLASS_NAME_TABLE: &[(u32, &str)] = &[
    (RenderObjClassId::Unknown as u32, "CLASSID_UNKNOWN"),
    (RenderObjClassId::Mesh as u32, "CLASSID_MESH"),
    (RenderObjClassId::HModel as u32, "CLASSID_HMODEL"),
    (RenderObjClassId::DistLod as u32, "CLASSID_DISTLOD"),
    (
        RenderObjClassId::PredLodGroup as u32,
        "CLASSID_PREDLODGROUP",
    ),
    (RenderObjClassId::TileMap as u32, "CLASSID_TILEMAP"),
    (RenderObjClassId::Image3D as u32, "CLASSID_IMAGE3D"),
    (RenderObjClassId::Line3D as u32, "CLASSID_LINE3D"),
    (RenderObjClassId::Bitmap2D as u32, "CLASSID_BITMAP2D"),
    (RenderObjClassId::Camera as u32, "CLASSID_CAMERA"),
    (RenderObjClassId::DynaMesh as u32, "CLASSID_DYNAMESH"),
    (
        RenderObjClassId::DynaScreenMesh as u32,
        "CLASSID_DYNASCREENMESH",
    ),
    (RenderObjClassId::TextDraw as u32, "CLASSID_TEXTDRAW"),
    (RenderObjClassId::Fog as u32, "CLASSID_FOG"),
    (RenderObjClassId::LayerFog as u32, "CLASSID_LAYERFOG"),
    (RenderObjClassId::Light as u32, "CLASSID_LIGHT"),
    (
        RenderObjClassId::ParticleEmitter as u32,
        "CLASSID_PARTICLEEMITTER",
    ),
    (
        RenderObjClassId::ParticleBuffer as u32,
        "CLASSID_PARTICLEBUFFER",
    ),
    (
        RenderObjClassId::ScreenPointGroup as u32,
        "CLASSID_SCREENPOINTGROUP",
    ),
    (
        RenderObjClassId::ViewPointGroup as u32,
        "CLASSID_VIEWPOINTGROUP",
    ),
    (
        RenderObjClassId::WorldPointGroup as u32,
        "CLASSID_WORLDPOINTGROUP",
    ),
    (RenderObjClassId::Text2D as u32, "CLASSID_TEXT2D"),
    (RenderObjClassId::Text3D as u32, "CLASSID_TEXT3D"),
    (RenderObjClassId::Null as u32, "CLASSID_NULL"),
    (RenderObjClassId::Collection as u32, "CLASSID_COLLECTION"),
    (RenderObjClassId::Flare as u32, "CLASSID_FLARE"),
    (RenderObjClassId::Hlod as u32, "CLASSID_HLOD"),
    (RenderObjClassId::AaBox as u32, "CLASSID_AABOX"),
    (RenderObjClassId::ObBox as u32, "CLASSID_OBBOX"),
    (RenderObjClassId::SegLine as u32, "CLASSID_SEGLINE"),
    (RenderObjClassId::Sphere as u32, "CLASSID_SPHERE"),
    (RenderObjClassId::Ring as u32, "CLASSID_RING"),
    (RenderObjClassId::BoundFog as u32, "CLASSID_BOUNDFOG"),
    (RenderObjClassId::Dazzle as u32, "CLASSID_DAZZLE"),
    (RenderObjClassId::Sound as u32, "CLASSID_SOUND"),
    (
        RenderObjClassId::SegLineTrail as u32,
        "CLASSID_SEGLINETRAIL",
    ),
    (RenderObjClassId::Land as u32, "CLASSID_LAND"),
    (RenderObjClassId::ShdMesh as u32, "CLASSID_SHDMESH"),
];

#[derive(Debug)]
pub enum ClassRegistryError {
    /// Attempted to register an ID that is already known.
    IdAlreadyRegistered {
        id: u32,
        existing_name: &'static str,
    },
    /// Attempted to register a type that already has an ID assigned.
    TypeAlreadyRegistered { id: u32, name: &'static str },
}

impl fmt::Display for ClassRegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClassRegistryError::IdAlreadyRegistered { id, existing_name } => {
                write!(
                    f,
                    "class id {id:#X} is already registered to '{existing_name}'"
                )
            }
            ClassRegistryError::TypeAlreadyRegistered { id, name } => {
                write!(
                    f,
                    "type already registered as '{name}' with class id {id:#X}"
                )
            }
        }
    }
}

impl std::error::Error for ClassRegistryError {}

impl ClassRegistry {
    pub fn register_class_name(
        &self,
        id: u32,
        name: &'static str,
    ) -> Result<(), ClassRegistryError> {
        let mut names = self
            .names
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let existing_name = *names.entry(id).or_insert(name);
        if existing_name == name {
            Ok(())
        } else {
            Err(ClassRegistryError::IdAlreadyRegistered { id, existing_name })
        }
    }

    pub fn register_builtin_class_names(&self) {
        for &(id, name) in CLASSID_NAME_TABLE.iter().chain(RENDEROBJ_CLASS_NAME_TABLE) {
            // A class name registered by the host takes precedence.
            let _ = self.register_class_name(id, name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_names_are_idempotent_but_conflicts_are_world_local() {
        let registry = ClassRegistry::new();
        registry.register_class_name(5, "Mesh").unwrap();
        registry.register_class_name(5, "Mesh").unwrap();
        assert!(matches!(
            registry.register_class_name(5, "Light"),
            Err(ClassRegistryError::IdAlreadyRegistered {
                id: 5,
                existing_name: "Mesh"
            })
        ));
        ClassRegistry::new()
            .register_class_name(5, "Light")
            .unwrap();
    }
}
