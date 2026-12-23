//! Scenarios shared by every Arcade run started from the same collection.

use crate::config::Scenario;
use std::sync::Arc;

/// Immutable, ordered set of scenarios a [`crate::minigame::MiniGameSession`] picks from.
///
/// A pick hands out a shared handle, and cloning the pool shares it, so no
/// scenario is copied after the pool is built.
///
/// # Examples
///
/// ```
/// use helix_trainer::config::ScenarioLoader;
/// use helix_trainer::minigame::{MiniGameSession, ScenarioPool};
///
/// let pool = ScenarioPool::from(ScenarioLoader::new().load_from_embedded("en")?);
/// let first = MiniGameSession::new(pool.clone(), None);
/// let second = MiniGameSession::new(pool, None);
/// # Ok::<(), helix_trainer::error::UserError>(())
/// ```
#[derive(Debug, Clone)]
pub struct ScenarioPool(Arc<[Arc<Scenario>]>);

impl ScenarioPool {
    pub(super) fn scenarios(&self) -> &[Arc<Scenario>] {
        &self.0
    }
}

impl From<Vec<Scenario>> for ScenarioPool {
    fn from(scenarios: Vec<Scenario>) -> Self {
        Self(scenarios.into_iter().map(Arc::new).collect())
    }
}
