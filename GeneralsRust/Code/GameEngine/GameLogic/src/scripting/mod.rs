//! Script data, execution, and match-owned query interfaces.

use std::collections::HashMap;
use std::fmt;
use serde::{Deserialize, Serialize};

pub mod chunk_codec;
pub mod conditions;
pub mod core;
pub mod engine;
pub mod events;
pub mod executor;
pub mod host_script_garrison;

pub use conditions::*;
pub(crate) use conditions::HostScriptQueryObject;
pub use conditions::HostScriptQuerySnapshot;
pub use conditions::HostTechBuildingCensus;
pub use conditions::host_object_did_enter;
pub use conditions::host_object_did_exit;
pub use core::*;
pub use engine::*;
pub use events::*;

/// Script execution priority levels
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum ScriptPriority {
    /// Background/ambient scripts
    Low = 0,
    /// Normal event scripts
    Normal = 1,
    /// Important gameplay scripts
    High = 2,
    /// Critical system scripts
    Critical = 3,
    /// Emergency/debug scripts
    Emergency = 4,
}

/// Script value types
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) enum ScriptValue {
    /// Null/None value
    Null,
    /// Boolean value
    Bool(bool),
    /// Integer value
    Int(i64),
    /// Float value  
    Float(f64),
    /// String value
    String(String),
    /// 3D coordinate
    Coord3D([f32; 3]),
    /// Object ID reference
    ObjectId(u32),
    /// Player ID reference
    PlayerId(u32),
    /// Team name
    Team(String),
    /// Array of values
    Array(Vec<ScriptValue>),
    /// Object/map of values
    Object(HashMap<String, ScriptValue>),
}

impl ScriptValue {
}

impl fmt::Display for ScriptValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScriptValue::Null => write!(f, "null"),
            ScriptValue::Bool(b) => write!(f, "{}", b),
            ScriptValue::Int(i) => write!(f, "{}", i),
            ScriptValue::Float(fl) => write!(f, "{}", fl),
            ScriptValue::String(s) => write!(f, "\"{}\"", s),
            ScriptValue::Coord3D(coord) => write!(f, "({}, {}, {})", coord[0], coord[1], coord[2]),
            ScriptValue::ObjectId(id) => write!(f, "Object({})", id),
            ScriptValue::PlayerId(id) => write!(f, "Player({})", id),
            ScriptValue::Team(team) => write!(f, "Team({})", team),
            ScriptValue::Array(arr) => {
                write!(f, "[")?;
                for (i, val) in arr.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", val)?;
                }
                write!(f, "]")
            }
            ScriptValue::Object(obj) => {
                write!(f, "{{")?;
                for (i, (key, val)) in obj.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}: {}", key, val)?;
                }
                write!(f, "}}")
            }
        }
    }
}

