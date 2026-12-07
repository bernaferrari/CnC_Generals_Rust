// Construction and production readiness for executable smoke runs.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConstructionWait {
    Pending,
    Ready(u32),
    TimedOut,
}

/// Keep the normal smoke bounded, while allowing longer diagnostic runs on
/// slow builds. Invalid or unreasonable input retains the normal timeout.
pub(crate) fn construction_timeout(value: Option<&str>) -> std::time::Duration {
    let seconds = value
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|seconds| (9..=900).contains(seconds))
        .unwrap_or(90);
    std::time::Duration::from_secs(seconds)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConstructionPhase {
    Building,
    Ready,
    Lost,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ConstructionStatus {
    pub id: u32,
    pub phase: ConstructionPhase,
}

impl ConstructionStatus {
    pub(crate) fn encode(self) -> String {
        let phase = match self.phase {
            ConstructionPhase::Building => "building",
            ConstructionPhase::Ready => "ready",
            ConstructionPhase::Lost => "lost",
        };
        format!("{}:{phase}", self.id)
    }

    pub(crate) fn decode(value: &str) -> Option<Self> {
        let (id, phase) = value.split_once(':')?;
        let phase = match phase {
            "building" => ConstructionPhase::Building,
            "ready" => ConstructionPhase::Ready,
            "lost" => ConstructionPhase::Lost,
            _ => return None,
        };
        Some(Self {
            id: id.parse().ok()?,
            phase,
        })
    }

    pub(crate) fn is_ready_for(self, id: u32) -> bool {
        self.id == id && self.phase == ConstructionPhase::Ready
    }
}

pub(crate) fn construction_wait(
    target: Option<u32>,
    status: Option<ConstructionStatus>,
    elapsed: std::time::Duration,
    timeout: std::time::Duration,
) -> ConstructionWait {
    if let Some(id) = target.filter(|id| status.is_some_and(|status| status.is_ready_for(*id))) {
        ConstructionWait::Ready(id)
    } else if elapsed > timeout {
        ConstructionWait::TimedOut
    } else {
        ConstructionWait::Pending
    }
}
