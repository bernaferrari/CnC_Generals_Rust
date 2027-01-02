//! Contain-module adapters and helix/mob/garrison/transport factories.
//! Split from `contain_module_overrides.rs`. Factory names stay identical.

use super::*;

#[derive(Debug, Clone)]
pub(crate) struct ContainModuleDataAdapter<T: Clone + Send + Sync + std::fmt::Debug + 'static> {
    base: BaseModuleData,
    contain: T,
}

impl<T: Clone + Send + Sync + std::fmt::Debug + 'static> ContainModuleDataAdapter<T> {
    pub(crate) fn new(contain: T) -> Self {
        Self {
            base: BaseModuleData::new(),
            contain,
        }
    }

    pub(crate) fn contain_data(&self) -> &T {
        &self.contain
    }
}

impl<T: Clone + Send + Sync + std::fmt::Debug + 'static> ModuleData
    for ContainModuleDataAdapter<T>
{
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.get_module_tag_name_key()
    }
}

/// Closed set of contain module data variants used by this port.
///
/// C++ has a finite list of contain module classes; representing that list as an enum keeps
/// call sites typed and avoids scattered `as_any().downcast_*` logic.
pub enum ContainModuleDataKind<'a> {
    Open(&'a OpenContainModuleData),
    Transport(&'a TransportContainModuleData),
    Garrison(&'a GarrisonContainModuleData),
    Tunnel(&'a TunnelContainModuleData),
    Overlord(&'a OverlordContainModuleData),
    Helix(&'a HelixContainModuleData),
    RailedTransport(&'a RailedTransportContainModuleData),
    RiderChange(&'a RiderChangeContainModuleData),
    InternetHack(&'a InternetHackContainModuleData),
    Heal(&'a HealContainModuleData),
    Cave(&'a CaveContainModuleData),
    Parachute(&'a ParachuteContainModuleData),
    MobNexus(&'a MobNexusContainModuleData),
}

impl<'a> ContainModuleDataKind<'a> {
    /// The original inherited OpenContain data, borrowed from one admitted module.
    pub fn open_data(&self) -> &'a OpenContainModuleData {
        match self {
            Self::Open(data) => data,
            Self::Transport(data) => &data.base,
            Self::Garrison(data) => &data.base,
            Self::Tunnel(data) => &data.base,
            Self::Overlord(data) => &data.base.base,
            Self::Helix(data) => &data.base.base,
            Self::RailedTransport(data) => &data.base.base,
            Self::RiderChange(data) => &data.base.base,
            Self::InternetHack(data) => &data.base.base,
            Self::Heal(data) => &data.base,
            Self::Cave(data) => &data.base,
            Self::Parachute(data) => &data.base,
            Self::MobNexus(data) => &data.base,
        }
    }

    pub fn from_module_data(module_data: &'a dyn ModuleData) -> Option<Self> {
        macro_rules! try_kind {
            ($data_ty:ty, $variant:ident) => {{
                let any = module_data.as_any();
                if let Some(data) = any.downcast_ref::<$data_ty>() {
                    return Some(Self::$variant(data));
                }
                if let Some(adapter) = any.downcast_ref::<ContainModuleDataAdapter<$data_ty>>() {
                    return Some(Self::$variant(adapter.contain_data()));
                }
            }};
        }

        try_kind!(OpenContainModuleData, Open);
        try_kind!(TransportContainModuleData, Transport);
        try_kind!(GarrisonContainModuleData, Garrison);
        try_kind!(TunnelContainModuleData, Tunnel);
        try_kind!(OverlordContainModuleData, Overlord);
        try_kind!(HelixContainModuleData, Helix);
        try_kind!(RailedTransportContainModuleData, RailedTransport);
        try_kind!(RiderChangeContainModuleData, RiderChange);
        try_kind!(InternetHackContainModuleData, InternetHack);
        try_kind!(HealContainModuleData, Heal);
        try_kind!(CaveContainModuleData, Cave);
        try_kind!(ParachuteContainModuleData, Parachute);
        try_kind!(MobNexusContainModuleData, MobNexus);

        None
    }
}

