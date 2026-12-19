//! Module descriptor lists, nuggets, parsing mode, and copied-module policy.
use super::*;

/// Module parsing modes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) enum ModuleParseMode {
    Normal,
    AddRemoveReplace,
    Inheritable,
    OverrideableByLikeKind,
}

/// Module information container
#[derive(Debug, Clone)]
pub struct ModuleInfo {
    info: Vec<ModuleNugget>,
}

/// Read-only view describing a single module entry stored within `ModuleInfo`.
#[derive(Debug, Clone, Copy)]
pub struct ModuleInfoEntry<'a> {
    pub name: &'a AsciiString,
    pub module_tag: &'a AsciiString,
    pub data: &'a ModuleDataHandle,
    pub interface_mask: i32,
    pub inheritable: bool,
    pub overrideable_by_like_kind: bool,
    pub copied_from_default: bool,
}

#[derive(Debug, Clone)]
pub struct ModuleNugget {
    name: AsciiString,
    module_tag: AsciiString,
    data: ModuleDataHandle,
    interface_mask: i32,
    copied_from_default: bool,
    inheritable: bool,
    overrideable_by_like_kind: bool,
}

impl ModuleNugget {
    fn new(
        name: AsciiString,
        module_tag: AsciiString,
        data: ModuleDataHandle,
        interface_mask: i32,
        inheritable: bool,
        overrideable_by_like_kind: bool,
    ) -> Self {
        Self {
            name,
            module_tag,
            data,
            interface_mask,
            copied_from_default: false,
            inheritable,
            overrideable_by_like_kind,
        }
    }
}

impl<'a> From<&'a ModuleNugget> for ModuleInfoEntry<'a> {
    fn from(nugget: &'a ModuleNugget) -> Self {
        Self {
            name: &nugget.name,
            module_tag: &nugget.module_tag,
            data: &nugget.data,
            interface_mask: nugget.interface_mask,
            inheritable: nugget.inheritable,
            overrideable_by_like_kind: nugget.overrideable_by_like_kind,
            copied_from_default: nugget.copied_from_default,
        }
    }
}

/// Summary of the data needed to instantiate a module entry.
#[derive(Debug, Clone)]
pub struct ModuleDescriptor {
    pub name: AsciiString,
    pub module_tag: AsciiString,
    pub interface_mask: ModuleInterfaceType,
    pub inheritable: bool,
    pub overrideable_by_like_kind: bool,
    pub copied_from_default: bool,
}

impl ModuleDescriptor {
    /// Returns `true` when the descriptor advertises the supplied interface flag.
    pub fn supports(&self, interface: ModuleInterfaceType) -> bool {
        (self.interface_mask.0 & interface.0) != 0
    }
}

/// Collection of descriptors grouped by legacy module families.
#[derive(Debug, Clone, Default)]
pub struct ModuleDescriptorSet {
    pub behavior: Vec<ModuleDescriptor>,
    pub draw: Vec<ModuleDescriptor>,
    pub client_update: Vec<ModuleDescriptor>,
}

impl ModuleDescriptorSet {
    /// Returns the descriptor slice that matches the requested module type.
    pub fn for_type(&self, module_type: ModuleType) -> &[ModuleDescriptor] {
        match module_type {
            ModuleType::Behavior => &self.behavior,
            ModuleType::Draw => &self.draw,
            ModuleType::ClientUpdate => &self.client_update,
        }
    }

    /// Returns a mutable descriptor list for the requested module type.
    pub fn for_type_mut(&mut self, module_type: ModuleType) -> &mut Vec<ModuleDescriptor> {
        match module_type {
            ModuleType::Behavior => &mut self.behavior,
            ModuleType::Draw => &mut self.draw,
            ModuleType::ClientUpdate => &mut self.client_update,
        }
    }
}

impl<'a> ModuleInfoEntry<'a> {
    pub fn interface_flags(&self) -> ModuleInterfaceType {
        ModuleInterfaceType(self.interface_mask as u32)
    }

    pub fn supports(&self, interface: ModuleInterfaceType) -> bool {
        (self.interface_mask as u32 & interface.0) != 0
    }

    pub fn to_descriptor(&self) -> ModuleDescriptor {
        ModuleDescriptor {
            name: self.name.clone(),
            module_tag: self.module_tag.clone(),
            interface_mask: self.interface_flags(),
            inheritable: self.inheritable,
            overrideable_by_like_kind: self.overrideable_by_like_kind,
            copied_from_default: self.copied_from_default,
        }
    }
}

/// Pure C++ copied-module retention policy shared by effective content readers.
/// Call only after the caller has matched the incoming interface mask.
pub struct CopiedModulePolicy<'a> {
    pub name: &'a str,
    pub tag: &'a str,
    pub inheritable: bool,
    pub overrideable_by_like_kind: bool,
}

impl CopiedModulePolicy<'_> {
    pub fn survives_override(
        &self,
        new_name: &str,
        is_trainable: bool,
        disallowed: bool,
        candidate: bool,
    ) -> bool {
        if self.inheritable {
            self.tag != "ModuleTag_DefaultAutoHealBehavior" || is_trainable
        } else {
            self.overrideable_by_like_kind && self.name != new_name && !disallowed && candidate
        }
    }
}

impl ModuleInfo {
    pub fn new() -> Self {
        Self { info: Vec::new() }
    }

    pub fn add_module_info(
        &mut self,
        name: AsciiString,
        module_tag: AsciiString,
        data: ModuleDataHandle,
        interface_mask: i32,
        inheritable: bool,
        overrideable_by_like_kind: bool,
    ) {
        let nugget = ModuleNugget::new(
            name,
            module_tag,
            data,
            interface_mask,
            inheritable,
            overrideable_by_like_kind,
        );
        self.info.push(nugget);
    }

    pub fn get_nugget_with_tag(&self, tag: &AsciiString) -> Option<&ModuleNugget> {
        self.info.iter().find(|nugget| &nugget.module_tag == tag)
    }

    pub fn get_count(&self) -> usize {
        self.info.len()
    }

    pub fn get_nth_name(&self, index: usize) -> Option<&AsciiString> {
        self.info.get(index).map(|nugget| &nugget.name)
    }

    pub fn get_nth_tag(&self, index: usize) -> Option<&AsciiString> {
        self.info.get(index).map(|nugget| &nugget.module_tag)
    }

    pub fn get_nth_data(&self, index: usize) -> Option<&ModuleDataHandle> {
        self.info.get(index).map(|nugget| &nugget.data)
    }

    pub(super) fn replace_first_ai_module_data(&mut self, data: ModuleDataHandle) -> bool {
        if let Some(nugget) = self
            .info
            .iter_mut()
            .find(|nugget| nugget.data.read().is_ai_module_data())
        {
            nugget.data = data;
            return true;
        }
        false
    }

    pub(super) fn remap_data(&mut self, remap: &mut impl FnMut(&ModuleDataHandle) -> ModuleDataHandle) {
        for nugget in &mut self.info {
            nugget.data = remap(&nugget.data);
        }
    }

    pub fn descriptors(&self) -> Vec<ModuleDescriptor> {
        self.info
            .iter()
            .map(|n| ModuleInfoEntry::from(n).to_descriptor())
            .collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = ModuleInfoEntry<'_>> {
        self.info.iter().map(ModuleInfoEntry::from)
    }

    pub fn is_empty(&self) -> bool {
        self.info.is_empty()
    }

    pub fn clear(&mut self) {
        self.info.clear();
    }

    pub fn set_copied_from_default(&mut self, value: bool) {
        for nugget in &mut self.info {
            nugget.copied_from_default = value;
        }
    }

    pub fn clear_module_data_with_tag(
        &mut self,
        tag_to_clear: &AsciiString,
    ) -> Option<AsciiString> {
        if let Some(pos) = self
            .info
            .iter()
            .position(|nugget| &nugget.module_tag == tag_to_clear)
        {
            let removed = self.info.remove(pos);
            return Some(removed.name);
        }
        None
    }

    pub fn clear_copied_from_default_entries(
        &mut self,
        interface_mask: i32,
        new_name: &AsciiString,
        is_trainable: bool,
        disallowed: bool,
        candidate: bool,
    ) -> bool {
        // C++ Reference: ThingTemplate.cpp line 382-455 clearCopiedFromDefaultEntries
        //
        // KindOf masks computed by the caller so we do not borrow ThingTemplate
        // while mutating ModuleInfo owned by that same template.
        let mut removed_any = false;
        let mut i = 0;
        while i < self.info.len() {
            let nugget = &self.info[i];
            if (nugget.interface_mask & interface_mask) != 0 && nugget.copied_from_default {
                let policy = CopiedModulePolicy {
                    name: nugget.name.as_str(),
                    tag: nugget.module_tag.as_str(),
                    inheritable: nugget.inheritable,
                    overrideable_by_like_kind: nugget.overrideable_by_like_kind,
                };
                if !policy.survives_override(new_name.as_str(), is_trainable, disallowed, candidate)
                {
                    self.info.remove(i);
                    removed_any = true;
                    continue;
                }
            }
            i += 1;
        }

        removed_any
    }

    pub fn clear_ai_module_info(&mut self) -> bool {
        let initial_len = self.info.len();
        self.info.retain(|nugget| !nugget.data.read().is_ai_module_data());
        self.info.len() != initial_len
    }
}
