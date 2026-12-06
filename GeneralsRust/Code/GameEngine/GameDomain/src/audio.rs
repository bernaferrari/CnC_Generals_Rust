/// Audio affect flags - what audio types to affect
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioAffect {
    Music = 0x01,
    Sound = 0x02,
    Sound3D = 0x04,
    SoundEffects = 0x06, // Sound | Sound3D
    Speech = 0x08,
    All = 0x0F,
    SystemSetting = 0x10,
    MusicSystemSetting = 0x11,
    SoundSystemSetting = 0x12,
    Sound3DSystemSetting = 0x14,
    SoundEffectsSystemSetting = 0x16,
    SpeechSystemSetting = 0x18,
    AllSystemSetting = 0x1F,
    Ambient = 0x20,
}

impl AudioAffect {
    pub const fn bits(self) -> u32 {
        self as u32
    }

    pub const fn has(self, flag: AudioAffect) -> bool {
        (self.bits() & flag.bits()) != 0
    }

    pub const fn from_bits(bits: u32) -> Option<Self> {
        match bits {
            0x01 => Some(Self::Music),
            0x02 => Some(Self::Sound),
            0x04 => Some(Self::Sound3D),
            0x06 => Some(Self::SoundEffects),
            0x08 => Some(Self::Speech),
            0x0F => Some(Self::All),
            0x10 => Some(Self::SystemSetting),
            0x11 => Some(Self::MusicSystemSetting),
            0x12 => Some(Self::SoundSystemSetting),
            0x14 => Some(Self::Sound3DSystemSetting),
            0x16 => Some(Self::SoundEffectsSystemSetting),
            0x18 => Some(Self::SpeechSystemSetting),
            0x1F => Some(Self::AllSystemSetting),
            0x20 => Some(Self::Ambient),
            _ => None,
        }
    }
}
