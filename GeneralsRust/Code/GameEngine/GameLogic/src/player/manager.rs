use super::{Player, PlayerType, player_list};
use crate::commands::command_processor::AIManager;
use crate::common::{CommandSourceType, Coord3D, ObjectID};
use crate::helpers::TheThingFactory;
use crate::modules::AIUpdateInterfaceExt;
use crate::object::object_factory::{ObjectFactory, get_object_factory};
use log::{trace, warn};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

