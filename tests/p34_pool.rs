//! #636: Arcade selections share pooled scenarios instead of cloning them.
//! Separate target: it needs `minigame::ScenarioPool`.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use common::delete_scenario;
use helix_trainer::minigame::{MiniGameSession, ScenarioPool};

#[test]
fn test_636_sessions_hand_out_the_pooled_scenario() {
    let pool = ScenarioPool::from(vec![delete_scenario("accept_pool")]);
    let start = |pool: ScenarioPool| {
        let mut session = MiniGameSession::new(pool, None);
        session.start();
        while session.current_scenario().is_none() {
            session.tick_countdown();
        }
        session
    };

    let first = start(pool.clone());
    let second = start(pool);

    let picked = |session: &MiniGameSession| {
        std::ptr::from_ref(session.current_scenario().expect("playing").scenario())
    };
    assert_eq!(picked(&first), picked(&second));
}
