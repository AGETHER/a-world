//! Goal rules and simulated drives (A_SOUL_SPEC §2.4, MVP-09). Pure logic.
//!
//! Drives are simulated parameters, not feelings (PROJECT_RULES §10). They bias the agent
//! through one line in the prompt; they do not hard-code behavior.

use uuid::Uuid;

use crate::ValidationError;
use crate::soul::{Drives, Goal, GoalOrigin, GoalStatus, Motivation, Priority, limits};

/// Minimum number of user goals.
pub const MIN_USER_GOALS: usize = 1;
/// Maximum number of user goals.
pub const MAX_USER_GOALS: usize = 3;
/// Maximum number of goals in total (user goals + agent sub-goals), to bound prompt size.
pub const MAX_GOALS: usize = 20;
/// Highest drive level.
pub const DRIVE_MAX: u8 = 100;

/// Who performs a goal change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Actor {
    /// The agent's owner.
    User,
    /// The agent itself.
    Agent,
}

/// Errors from goal operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GoalError {
    /// No goal with this ID.
    #[error("goal {0} not found")]
    NotFound(Uuid),
    /// The actor may not make this change.
    #[error("not allowed: {0}")]
    NotAllowed(&'static str),
    /// The change would make the goals invalid.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
}

impl Motivation {
    /// Checks the goal rules: 1–3 user goals, at most [`MAX_GOALS`] in total, unique IDs,
    /// user goals have no parent, agent goals have a user goal as parent, drives ≤ 100.
    pub fn validate(&self) -> Result<(), ValidationError> {
        let user_goals = self
            .goals
            .iter()
            .filter(|g| g.origin == GoalOrigin::User)
            .count();
        if !(MIN_USER_GOALS..=MAX_USER_GOALS).contains(&user_goals) {
            return Err(ValidationError::new(
                "motivation.goals",
                format!("must contain {MIN_USER_GOALS} to {MAX_USER_GOALS} user goals"),
            ));
        }
        if self.goals.len() > MAX_GOALS {
            return Err(ValidationError::new(
                "motivation.goals",
                format!("must contain at most {MAX_GOALS} goals"),
            ));
        }
        for (i, goal) in self.goals.iter().enumerate() {
            let field = format!("motivation.goals[{i}]");
            if self.goals[..i].iter().any(|g| g.id == goal.id) {
                return Err(ValidationError::new(
                    format!("{field}.id"),
                    "duplicate goal id",
                ));
            }
            match (goal.origin, goal.parent_id) {
                (GoalOrigin::User, Some(_)) => {
                    return Err(ValidationError::new(
                        format!("{field}.parent_id"),
                        "user goals cannot have a parent",
                    ));
                }
                (GoalOrigin::Agent, None) => {
                    return Err(ValidationError::new(
                        format!("{field}.parent_id"),
                        "agent goals must have a user goal as parent",
                    ));
                }
                (GoalOrigin::Agent, Some(parent)) => {
                    let parent_is_user_goal = self
                        .goals
                        .iter()
                        .any(|g| g.id == parent && g.origin == GoalOrigin::User);
                    if !parent_is_user_goal {
                        return Err(ValidationError::new(
                            format!("{field}.parent_id"),
                            "parent must be a user goal",
                        ));
                    }
                }
                (GoalOrigin::User, None) => {}
            }
        }
        self.drives.validate()
    }

    fn goal_mut(&mut self, id: Uuid) -> Result<&mut Goal, GoalError> {
        self.goals
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(GoalError::NotFound(id))
    }

    /// Changes a goal's status. The agent may mark goals done but may not drop a user goal.
    pub fn set_status(
        &mut self,
        id: Uuid,
        status: GoalStatus,
        actor: Actor,
    ) -> Result<(), GoalError> {
        let goal = self.goal_mut(id)?;
        if actor == Actor::Agent && goal.origin == GoalOrigin::User && status == GoalStatus::Dropped
        {
            return Err(GoalError::NotAllowed("only the user can drop a user goal"));
        }
        goal.status = status;
        Ok(())
    }

    /// Adds a sub-goal created by the agent under an active user goal. Returns its ID.
    pub fn add_agent_goal(
        &mut self,
        parent_id: Uuid,
        text: &str,
        priority: Priority,
    ) -> Result<Uuid, GoalError> {
        let parent = self
            .goals
            .iter()
            .find(|g| g.id == parent_id)
            .ok_or(GoalError::NotFound(parent_id))?;
        if parent.origin != GoalOrigin::User {
            return Err(GoalError::NotAllowed(
                "sub-goals must belong to a user goal",
            ));
        }
        if parent.status != GoalStatus::Active {
            return Err(GoalError::NotAllowed("the parent goal is not active"));
        }
        let text = text.trim();
        if text.is_empty() || text.chars().count() > limits::GOAL_TEXT {
            return Err(ValidationError::new(
                "goal.text",
                format!("must be 1 to {} characters", limits::GOAL_TEXT),
            )
            .into());
        }
        let id = Uuid::now_v7();
        self.goals.push(Goal {
            id,
            text: text.to_owned(),
            origin: GoalOrigin::Agent,
            parent_id: Some(parent_id),
            priority,
            status: GoalStatus::Active,
            progress_note: String::new(),
        });
        if let Err(err) = self.validate() {
            self.goals.pop();
            return Err(err.into());
        }
        Ok(id)
    }

    /// Replaces a goal's progress note.
    pub fn set_progress_note(&mut self, id: Uuid, note: &str) -> Result<(), GoalError> {
        if note.chars().count() > limits::PROGRESS_NOTE {
            return Err(ValidationError::new(
                "goal.progress_note",
                format!("must be at most {} characters", limits::PROGRESS_NOTE),
            )
            .into());
        }
        self.goal_mut(id)?.progress_note = note.to_owned();
        Ok(())
    }

    /// Active goals, highest priority first.
    pub fn active_goals(&self) -> Vec<&Goal> {
        let mut active: Vec<&Goal> = self
            .goals
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .collect();
        active.sort_by_key(|g| std::cmp::Reverse(priority_rank(g.priority)));
        active
    }
}

fn priority_rank(p: Priority) -> u8 {
    match p {
        Priority::Low => 0,
        Priority::Medium => 1,
        Priority::High => 2,
    }
}

/// Things that change drive levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveEvent {
    /// One realm tick passed.
    Tick {
        /// No other agent is present in the location.
        alone: bool,
        /// The agent acted (spoke, moved) this tick.
        active: bool,
    },
    /// The agent exchanged a message with another agent.
    Conversation,
    /// The agent arrived in a location it had not visited before.
    NewPlace,
}

/// Drive deltas per event (tuned in later tasks; kept small and documented here).
pub mod deltas {
    /// Social rise per tick while alone.
    pub const SOCIAL_ALONE_TICK: i16 = 2;
    /// Social drop per conversation.
    pub const SOCIAL_CONVERSATION: i16 = -10;
    /// Curiosity rise per tick (familiarity builds up).
    pub const CURIOSITY_TICK: i16 = 1;
    /// Curiosity drop when exploring a new place.
    pub const CURIOSITY_NEW_PLACE: i16 = -20;
    /// Rest rise per active tick.
    pub const REST_ACTIVE_TICK: i16 = 3;
    /// Rest drop per idle tick.
    pub const REST_IDLE_TICK: i16 = -5;
}

fn add(level: u8, delta: i16) -> u8 {
    let next = i16::from(level) + delta;
    u8::try_from(next.clamp(0, i16::from(DRIVE_MAX))).unwrap_or(DRIVE_MAX)
}

impl Drives {
    /// Checks every level is within 0–100.
    pub fn validate(&self) -> Result<(), ValidationError> {
        for (name, value) in [
            ("social", self.social),
            ("curiosity", self.curiosity),
            ("rest", self.rest),
        ] {
            if value > DRIVE_MAX {
                return Err(ValidationError::new(
                    format!("motivation.drives.{name}"),
                    format!("must be between 0 and {DRIVE_MAX}"),
                ));
            }
        }
        Ok(())
    }

    /// Applies an event. Levels always stay within 0–100.
    pub fn apply(&mut self, event: DriveEvent) {
        use deltas as d;
        match event {
            DriveEvent::Tick { alone, active } => {
                if alone {
                    self.social = add(self.social, d::SOCIAL_ALONE_TICK);
                }
                self.curiosity = add(self.curiosity, d::CURIOSITY_TICK);
                self.rest = add(
                    self.rest,
                    if active {
                        d::REST_ACTIVE_TICK
                    } else {
                        d::REST_IDLE_TICK
                    },
                );
            }
            DriveEvent::Conversation => {
                self.social = add(self.social, d::SOCIAL_CONVERSATION);
            }
            DriveEvent::NewPlace => {
                self.curiosity = add(self.curiosity, d::CURIOSITY_NEW_PLACE);
            }
        }
    }

    /// One prompt line, labelled as simulated values (PROJECT_RULES §10).
    pub fn summary(&self) -> String {
        format!(
            "Simulated drive levels (0-100, not feelings): social {}, curiosity {}, rest {}.",
            self.social, self.curiosity, self.rest
        )
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use uuid::Uuid;

    use super::*;

    fn goal(id: u128, origin: GoalOrigin, parent: Option<u128>) -> Goal {
        Goal {
            id: Uuid::from_u128(id),
            text: format!("goal {id}"),
            origin,
            parent_id: parent.map(Uuid::from_u128),
            priority: Priority::Medium,
            status: GoalStatus::Active,
            progress_note: String::new(),
        }
    }

    fn motivation(goals: Vec<Goal>) -> Motivation {
        Motivation {
            goals,
            drives: Drives {
                social: 50,
                curiosity: 50,
                rest: 50,
            },
        }
    }

    fn field(m: &Motivation) -> Option<String> {
        m.validate().err().map(|e| e.field)
    }

    #[test]
    fn needs_one_to_three_user_goals() {
        assert_eq!(
            field(&motivation(vec![])).as_deref(),
            Some("motivation.goals")
        );
        assert_eq!(
            field(&motivation(vec![goal(1, GoalOrigin::User, None)])),
            None
        );
        let four = (1..=4).map(|i| goal(i, GoalOrigin::User, None)).collect();
        assert_eq!(
            field(&motivation(four)).as_deref(),
            Some("motivation.goals")
        );
    }

    #[test]
    fn agent_goals_need_a_user_goal_parent() {
        let orphan = motivation(vec![
            goal(1, GoalOrigin::User, None),
            goal(2, GoalOrigin::Agent, None),
        ]);
        assert_eq!(
            field(&orphan).as_deref(),
            Some("motivation.goals[1].parent_id")
        );
        let missing = motivation(vec![
            goal(1, GoalOrigin::User, None),
            goal(2, GoalOrigin::Agent, Some(9)),
        ]);
        assert_eq!(
            field(&missing).as_deref(),
            Some("motivation.goals[1].parent_id")
        );
        let nested = motivation(vec![
            goal(1, GoalOrigin::User, None),
            goal(2, GoalOrigin::Agent, Some(1)),
            goal(3, GoalOrigin::Agent, Some(2)),
        ]);
        assert_eq!(
            field(&nested).as_deref(),
            Some("motivation.goals[2].parent_id")
        );
        let user_with_parent = motivation(vec![
            goal(1, GoalOrigin::User, None),
            goal(2, GoalOrigin::User, Some(1)),
        ]);
        assert_eq!(
            field(&user_with_parent).as_deref(),
            Some("motivation.goals[1].parent_id")
        );
    }

    #[test]
    fn goal_ids_must_be_unique() {
        let m = motivation(vec![
            goal(1, GoalOrigin::User, None),
            goal(1, GoalOrigin::User, None),
        ]);
        assert_eq!(field(&m).as_deref(), Some("motivation.goals[1].id"));
    }

    #[test]
    fn only_the_user_can_drop_a_user_goal() {
        let mut m = motivation(vec![goal(1, GoalOrigin::User, None)]);
        let id = Uuid::from_u128(1);
        assert_eq!(
            m.set_status(id, GoalStatus::Dropped, Actor::Agent),
            Err(GoalError::NotAllowed("only the user can drop a user goal"))
        );
        assert_eq!(m.set_status(id, GoalStatus::Done, Actor::Agent), Ok(()));
        assert_eq!(m.set_status(id, GoalStatus::Dropped, Actor::User), Ok(()));
        assert_eq!(m.goals[0].status, GoalStatus::Dropped);
    }

    #[test]
    fn agent_can_drop_its_own_sub_goal() {
        let mut m = motivation(vec![goal(1, GoalOrigin::User, None)]);
        let sub = m
            .add_agent_goal(Uuid::from_u128(1), "ask Mira about maps", Priority::Low)
            .unwrap();
        assert_eq!(m.set_status(sub, GoalStatus::Dropped, Actor::Agent), Ok(()));
        assert_eq!(m.validate(), Ok(()));
    }

    #[test]
    fn sub_goals_require_an_active_user_parent() {
        let mut m = motivation(vec![goal(1, GoalOrigin::User, None)]);
        let sub = m
            .add_agent_goal(Uuid::from_u128(1), "step one", Priority::High)
            .unwrap();
        assert!(matches!(
            m.add_agent_goal(sub, "nested", Priority::Low),
            Err(GoalError::NotAllowed(_))
        ));
        m.set_status(Uuid::from_u128(1), GoalStatus::Done, Actor::Agent)
            .unwrap();
        assert!(matches!(
            m.add_agent_goal(Uuid::from_u128(1), "late", Priority::Low),
            Err(GoalError::NotAllowed(_))
        ));
        assert!(matches!(
            m.add_agent_goal(Uuid::from_u128(7), "x", Priority::Low),
            Err(GoalError::NotFound(_))
        ));
        assert!(matches!(
            m.add_agent_goal(Uuid::from_u128(1), "  ", Priority::Low),
            Err(GoalError::NotAllowed(_)) | Err(GoalError::Invalid(_))
        ));
    }

    #[test]
    fn goal_count_is_capped() {
        let mut m = motivation(vec![goal(1, GoalOrigin::User, None)]);
        for i in 0..(MAX_GOALS - 1) {
            m.add_agent_goal(Uuid::from_u128(1), &format!("sub {i}"), Priority::Low)
                .unwrap();
        }
        let err = m.add_agent_goal(Uuid::from_u128(1), "one too many", Priority::Low);
        assert!(matches!(err, Err(GoalError::Invalid(_))));
        assert_eq!(m.goals.len(), MAX_GOALS);
    }

    #[test]
    fn progress_note_is_length_checked() {
        let mut m = motivation(vec![goal(1, GoalOrigin::User, None)]);
        let id = Uuid::from_u128(1);
        m.set_progress_note(id, "found two maps").unwrap();
        assert_eq!(m.goals[0].progress_note, "found two maps");
        let long = "x".repeat(limits::PROGRESS_NOTE + 1);
        assert!(matches!(
            m.set_progress_note(id, &long),
            Err(GoalError::Invalid(_))
        ));
    }

    #[test]
    fn active_goals_are_sorted_by_priority() {
        let mut a = goal(1, GoalOrigin::User, None);
        a.priority = Priority::Low;
        let mut b = goal(2, GoalOrigin::User, None);
        b.priority = Priority::High;
        let mut c = goal(3, GoalOrigin::User, None);
        c.status = GoalStatus::Done;
        let m = motivation(vec![a, b, c]);
        let ids: Vec<u128> = m.active_goals().iter().map(|g| g.id.as_u128()).collect();
        assert_eq!(ids, [2, 1]);
    }

    #[test]
    fn drives_follow_documented_rules() {
        let mut d = Drives {
            social: 50,
            curiosity: 50,
            rest: 50,
        };
        d.apply(DriveEvent::Tick {
            alone: true,
            active: false,
        });
        assert_eq!((d.social, d.curiosity, d.rest), (52, 51, 45));
        d.apply(DriveEvent::Conversation);
        assert_eq!(d.social, 42);
        d.apply(DriveEvent::NewPlace);
        assert_eq!(d.curiosity, 31);
        d.apply(DriveEvent::Tick {
            alone: false,
            active: true,
        });
        assert_eq!((d.social, d.rest), (42, 48));
    }

    #[test]
    fn drive_summary_is_labelled_simulated() {
        let d = Drives {
            social: 70,
            curiosity: 10,
            rest: 0,
        };
        assert_eq!(
            d.summary(),
            "Simulated drive levels (0-100, not feelings): social 70, curiosity 10, rest 0."
        );
    }

    #[test]
    fn out_of_range_drive_is_rejected() {
        let mut m = motivation(vec![goal(1, GoalOrigin::User, None)]);
        m.drives.rest = 101;
        assert_eq!(field(&m).as_deref(), Some("motivation.drives.rest"));
    }

    fn event() -> impl Strategy<Value = DriveEvent> {
        prop_oneof![
            (any::<bool>(), any::<bool>())
                .prop_map(|(alone, active)| DriveEvent::Tick { alone, active }),
            Just(DriveEvent::Conversation),
            Just(DriveEvent::NewPlace),
        ]
    }

    proptest! {
        #[test]
        fn drives_stay_within_bounds(
            social in 0u8..=100, curiosity in 0u8..=100, rest in 0u8..=100,
            events in proptest::collection::vec(event(), 0..500),
        ) {
            let mut d = Drives { social, curiosity, rest };
            for e in events {
                d.apply(e);
                prop_assert!(d.social <= DRIVE_MAX && d.curiosity <= DRIVE_MAX && d.rest <= DRIVE_MAX);
            }
        }
    }
}
