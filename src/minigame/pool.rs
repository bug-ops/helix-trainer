//! Scenarios shared by every Arcade run started from the same collection.

use crate::config::Scenario;
use std::sync::Arc;

/// Immutable set of scenarios a [`crate::minigame::MiniGameSession`] picks from.
///
/// Cloning shares the pool instead of copying the scenarios.
#[derive(Debug, Clone)]
pub struct ScenarioPool(pub(super) Arc<Vec<Scenario>>);

impl From<Vec<Scenario>> for ScenarioPool {
    fn from(_scenarios: Vec<Scenario>) -> Self {
        todo!("#636")
    }
}

// TODO(#636): remove once callers build the pool from a `Vec`.
impl From<Arc<Vec<Scenario>>> for ScenarioPool {
    fn from(scenarios: Arc<Vec<Scenario>>) -> Self {
        Self(scenarios)
    }
}
