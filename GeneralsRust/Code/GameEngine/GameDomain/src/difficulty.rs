/// AI difficulty value carried by game metadata and frozen presentation frames.
///
/// C++ has three AI tiers (GameCommon.h SLOT_EASY/MED/BRUTAL_AI); the
/// hardest slot is DIFFICULTY_HARD, so no fourth tier exists here.
/// C++ AIPlayer only uses difficulty for the per-side supply-gatherer counts
/// (AISideInfo easy/normal/hard) and authored skill-set picks; it carries no
/// build-delay, resource, or aggression modifiers, so neither does this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AIDifficulty {
    Easy,
    Medium,
    Hard,
}
