//! Zero-file-I/O in-memory combat execution boundary for Web/server callers.
//!
//! Unlike `crate::service::state` (which loads/saves JSON files, acquires
//! encounter locks, checks campaign clocks, and appends `rolls.log`), this
//! module operates strictly on caller-supplied in-memory values:
//!
//! - Input: immutable `&EncounterState`, optional `&PendingContinuationState`,
//!   typed [`MemoryCommand`] (no paths, no CLI `--force` flag, no player dice),
//!   and trusted server-side [`ExecutionContext`].
//! - Output: [`ExecutionOutcome`] distinguishing [`ExecutionOutcome::Pending`],
//!   [`ExecutionOutcome::Settled`], and [`ExecutionOutcome::Rejected`].
//!
//! Execution always runs on a cloned trial copy, so the caller's input
//! `EncounterState` is never mutated even on `Pending` or `Rejected`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::content::schema::{MetamagicKind, ZoneSide};
use crate::engine::{self, AttackOptions, UnarmedOptions, UseOptions, ZoneCastOptions};
use crate::reactions::{AnsweredReaction, DieRoll, ReactionReplay, ReactionWindow, ReplayError};
use crate::service::names::canonical_name;
use crate::service::turn::{check_action_turn, check_turn, make_rng};
use crate::space::Facing;
use crate::state::EncounterState;

/// Schema version for serialized [`PendingContinuationState`] payloads.
pub const CONTINUATION_SCHEMA_VERSION: u32 = 1;

/// Trusted server-side execution context (never constructed from client input).
#[derive(Debug, Clone, Copy, Default)]
pub struct ExecutionContext {
    seed: Option<u64>,
    nonce: Option<u64>,
}

impl ExecutionContext {
    /// Non-deterministic server entropy for live play.
    pub fn random() -> Self {
        Self {
            seed: None,
            nonce: None,
        }
    }

    /// Deterministic RNG seed (for tests, replays, and controlled harnesses).
    pub fn seeded(seed: u64) -> Self {
        Self {
            seed: Some(seed),
            nonce: None,
        }
    }

    /// Deterministic seed and explicit reaction-window nonce.
    pub fn with_seed_and_nonce(seed: Option<u64>, nonce: u64) -> Self {
        Self {
            seed,
            nonce: Some(nonce),
        }
    }

    pub fn seed(&self) -> Option<u64> {
        self.seed
    }
}

/// Typed player/combat command accepted by the in-memory boundary.
///
/// Intentionally excludes file paths, CLI `--force` flags, and RNG seeds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MemoryCommand {
    Attack(MemoryAttackCommand),
    Cast(MemoryCastCommand),
    RespondReaction {
        reaction_id: String,
        actor: String,
        choice: ReactionAnswer,
    },
}

/// Explicit player choice for a pending reaction window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactionAnswer {
    Take,
    Pass,
}

/// Typed attack command without CLI force/path/seed fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryAttackCommand {
    pub attacker: String,
    pub target: String,
    #[serde(default)]
    pub attack: Option<String>,
    #[serde(default)]
    pub adv: bool,
    #[serde(default)]
    pub dis: bool,
    #[serde(default)]
    pub multi: bool,
    #[serde(default)]
    pub no_reactions: bool,
    #[serde(default)]
    pub nonlethal: bool,
    #[serde(default)]
    pub unarmed: bool,
    #[serde(default)]
    pub offhand: bool,
    #[serde(default)]
    pub adjacent: bool,
    #[serde(default)]
    pub one: bool,
    #[serde(default)]
    pub use_bi: bool,
    #[serde(default)]
    pub use_inspiration: bool,
}

/// Typed cast/ability command without CLI force/path/seed fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryCastCommand {
    pub who: String,
    pub ability: String,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub option: Option<usize>,
    #[serde(default)]
    pub slot: Option<i32>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub ignore_components: bool,
    #[serde(default)]
    pub confirm_manual: Option<bool>,
    #[serde(default)]
    pub adv: bool,
    #[serde(default)]
    pub dis: bool,
    #[serde(default)]
    pub no_reactions: bool,
    #[serde(default)]
    pub nonlethal: bool,
    #[serde(default)]
    pub exempt: Vec<String>,
    #[serde(default)]
    pub unanchored: bool,
    #[serde(default)]
    pub ring: bool,
    #[serde(default)]
    pub side: Option<ZoneSide>,
    #[serde(default)]
    pub facing: Option<Facing>,
    #[serde(default)]
    pub no_legendary_resist: bool,
    #[serde(default)]
    pub use_legendary_resist: bool,
    #[serde(default)]
    pub sustain: bool,
    #[serde(default)]
    pub amount: Option<u32>,
    #[serde(default)]
    pub metamagic: Option<MetamagicKind>,
    #[serde(default)]
    pub scroll: bool,
}

/// One die roll recorded during execution or frozen in a pending prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedDieRoll {
    pub sides: u32,
    pub value: u32,
}

impl From<DieRoll> for RecordedDieRoll {
    fn from(roll: DieRoll) -> Self {
        Self {
            sides: roll.sides(),
            value: roll.value(),
        }
    }
}

impl From<RecordedDieRoll> for DieRoll {
    fn from(roll: RecordedDieRoll) -> Self {
        Self::new(roll.sides, roll.value)
    }
}

/// Public, player-safe reaction prompt metadata.
///
/// Separate type from [`InternalReactionWindow`] and [`PendingContinuationState`]:
/// omits internal replay context, frozen dice prefix, RNG seed, and nonce.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicReactionNotice {
    pub id: String,
    pub who: String,
    pub reaction: String,
}

/// Server-internal reaction window metadata used strictly for replay verification.
///
/// Must NEVER be serialized directly to player-facing responses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InternalReactionWindow {
    pub id: String,
    pub who: String,
    pub reaction: String,
    pub context: String,
    pub rolls_used: usize,
}

impl InternalReactionWindow {
    pub fn to_public_notice(&self) -> PublicReactionNotice {
        PublicReactionNotice {
            id: self.id.clone(),
            who: self.who.clone(),
            reaction: self.reaction.clone(),
        }
    }

    pub fn prompt(&self) -> String {
        format!(
            "{} can use {}. Respond with take or pass for reaction `{}`.",
            self.who, self.reaction, self.id
        )
    }

    fn from_reaction_window(window: &ReactionWindow) -> Self {
        Self {
            id: window.id.clone(),
            who: window.who.clone(),
            reaction: window.reaction.clone(),
            context: window.context().to_owned(),
            rolls_used: window.rolls_used(),
        }
    }

    fn to_reaction_window(&self) -> ReactionWindow {
        ReactionWindow::from_parts(
            self.id.clone(),
            self.who.clone(),
            self.reaction.clone(),
            self.context.clone(),
            self.rolls_used,
        )
    }
}

/// One answered reaction recorded inside [`PendingContinuationState`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedReactionAnswer {
    pub window: InternalReactionWindow,
    pub take: bool,
}

/// Serializable server-internal continuation state saved while awaiting a reaction.
///
/// Persist this in SQLite (Phase 2) and never expose it to players.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingContinuationState {
    pub schema_version: u32,
    pub command: MemoryCommand,
    pub seed: Option<u64>,
    pub nonce: u64,
    pub choices: Vec<RecordedReactionAnswer>,
    pub rolls: Vec<RecordedDieRoll>,
    pub window: InternalReactionWindow,
}

impl PendingContinuationState {
    pub fn public_notice(&self) -> PublicReactionNotice {
        self.window.to_public_notice()
    }

    pub fn public_prompt(&self) -> String {
        self.window.prompt()
    }

    pub fn to_json(&self) -> std::result::Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn from_json(payload: &str) -> std::result::Result<Self, RejectionReason> {
        let parsed: Self =
            serde_json::from_str(payload).map_err(|_| RejectionReason::InvalidContinuation)?;
        if parsed.schema_version != CONTINUATION_SCHEMA_VERSION {
            return Err(RejectionReason::InvalidContinuation);
        }
        Ok(parsed)
    }
}

/// Typed rejection reasons returned without mutating state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum RejectionReason {
    EncounterClosed,
    PendingReactionExists { notice: PublicReactionNotice },
    NoPendingReaction,
    WrongReactionWindow,
    ReactionAlreadyAnswered,
    WrongActor,
    NotYourTurn,
    UnknownCombatant,
    DicePrefixDiverged,
    ReplayMismatch,
    InvalidContinuation,
    InvalidCommand { reason: String },
    RuleRefused { detail: String },
}

impl RejectionReason {
    pub fn code(&self) -> &'static str {
        match self {
            Self::EncounterClosed => "encounter_closed",
            Self::PendingReactionExists { .. } => "pending_reaction_exists",
            Self::NoPendingReaction => "no_pending_reaction",
            Self::WrongReactionWindow => "wrong_reaction_window",
            Self::ReactionAlreadyAnswered => "reaction_already_answered",
            Self::WrongActor => "wrong_actor",
            Self::NotYourTurn => "not_your_turn",
            Self::UnknownCombatant => "unknown_combatant",
            Self::DicePrefixDiverged => "dice_prefix_diverged",
            Self::ReplayMismatch => "replay_mismatch",
            Self::InvalidContinuation => "invalid_continuation",
            Self::InvalidCommand { .. } => "invalid_command",
            Self::RuleRefused { .. } => "rule_refused",
        }
    }

    /// Safe, player-facing error summary omitting internal replay context,
    /// seeds, nonces, and filesystem details.
    pub fn public_message(&self) -> String {
        match self {
            Self::EncounterClosed => "encounter is closed".to_string(),
            Self::PendingReactionExists { notice } => {
                format!(
                    "waiting for reaction `{}` by {}",
                    notice.reaction, notice.who
                )
            }
            Self::NoPendingReaction => "no reaction is currently pending".to_string(),
            Self::WrongReactionWindow => "reaction ID does not match the active window".to_string(),
            Self::ReactionAlreadyAnswered => {
                "that reaction window was already answered".to_string()
            }
            Self::WrongActor => "actor is not eligible to answer this reaction window".to_string(),
            Self::NotYourTurn => "cannot perform this action outside your turn".to_string(),
            Self::UnknownCombatant => "specified combatant was not found".to_string(),
            Self::DicePrefixDiverged => {
                "recorded dice sequence diverged from replay; state unchanged".to_string()
            }
            Self::ReplayMismatch => {
                "pending reaction no longer matches the combat event; state unchanged".to_string()
            }
            Self::InvalidContinuation => "stored continuation state is invalid".to_string(),
            Self::InvalidCommand { reason } => reason.clone(),
            Self::RuleRefused { detail } => detail.clone(),
        }
    }
}

/// Per-combatant resource delta between input state and settled state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceDelta {
    pub combatant: String,
    pub hp_delta: i32,
    pub temp_hp_delta: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_used: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonus_action_used: Option<bool>,
    pub reaction_spent: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pools: BTreeMap<String, i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions_added: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions_removed: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position_changed: Option<(String, String)>,
}

/// Category for structured settlement events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CombatEventKind {
    Attack,
    Cast,
    Reaction,
    Damage,
    Condition,
    System,
}

/// Structured combat event emitted on settlement (no CLI text parsing needed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombatEvent {
    pub kind: CombatEventKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ability: Option<String>,
    pub detail: String,
    pub is_public: bool,
}

/// Three-way result of executing one in-memory combat command.
#[derive(Debug, Clone)]
pub enum ExecutionOutcome {
    Pending {
        continuation: PendingContinuationState,
        notice: PublicReactionNotice,
        prompt: String,
    },
    Settled {
        next_state: EncounterState,
        resource_deltas: Vec<ResourceDelta>,
        events: Vec<CombatEvent>,
        dice_rolls: Vec<RecordedDieRoll>,
    },
    Rejected {
        reason: RejectionReason,
    },
}

/// Execute one combat command purely in memory with zero file I/O.
///
/// The input `state` and `pending` are never modified.
pub fn execute_command(
    state: &EncounterState,
    pending: Option<&PendingContinuationState>,
    command: &MemoryCommand,
    ctx: &ExecutionContext,
) -> ExecutionOutcome {
    if state
        .registration
        .as_ref()
        .is_some_and(|entry| entry.is_closed())
    {
        return ExecutionOutcome::Rejected {
            reason: RejectionReason::EncounterClosed,
        };
    }

    match command {
        MemoryCommand::RespondReaction {
            reaction_id,
            actor,
            choice,
        } => {
            let Some(cont) = pending else {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::NoPendingReaction,
                };
            };
            if cont.schema_version != CONTINUATION_SCHEMA_VERSION {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::InvalidContinuation,
                };
            }
            if cont
                .choices
                .iter()
                .any(|answered| answered.window.id == *reaction_id)
            {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::ReactionAlreadyAnswered,
                };
            }
            if cont.window.id != *reaction_id {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::WrongReactionWindow,
                };
            }
            if !cont.window.who.eq_ignore_ascii_case(actor.trim()) {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::WrongActor,
                };
            }
            if cont.rolls.iter().any(|r| r.value == 0 || r.value > r.sides) {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::DicePrefixDiverged,
                };
            }
            if matches!(cont.command, MemoryCommand::RespondReaction { .. }) {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::InvalidContinuation,
                };
            }

            let mut updated_choices = cont.choices.clone();
            updated_choices.push(RecordedReactionAnswer {
                window: cont.window.clone(),
                take: *choice == ReactionAnswer::Take,
            });
            let prefix: Vec<DieRoll> = cont.rolls.iter().copied().map(Into::into).collect();
            run_with_replay(
                state,
                &cont.command,
                cont.seed,
                cont.nonce,
                updated_choices,
                prefix,
                Some((actor.clone(), *choice)),
            )
        }
        MemoryCommand::Attack(_) | MemoryCommand::Cast(_) => {
            if let Some(cont) = pending {
                return ExecutionOutcome::Rejected {
                    reason: RejectionReason::PendingReactionExists {
                        notice: cont.public_notice(),
                    },
                };
            }
            let nonce = ctx.nonce.unwrap_or_else(rand::random);
            run_with_replay(
                state,
                command,
                ctx.seed,
                nonce,
                Vec::new(),
                Vec::new(),
                None,
            )
        }
    }
}

fn run_with_replay(
    original_state: &EncounterState,
    command: &MemoryCommand,
    seed: Option<u64>,
    nonce: u64,
    choices: Vec<RecordedReactionAnswer>,
    rolls_prefix: Vec<DieRoll>,
    reaction_event: Option<(String, ReactionAnswer)>,
) -> ExecutionOutcome {
    let mut trial = original_state.clone();
    trial.pending_command = None;
    trial.refresh_schema_version();

    let replay_answers: Vec<AnsweredReaction> = choices
        .iter()
        .map(|entry| AnsweredReaction {
            window: entry.window.to_reaction_window(),
            take: entry.take,
        })
        .collect();
    let replay = ReactionReplay::new(nonce, replay_answers);
    let mut rng = replay.dice(make_rng(seed), rolls_prefix, seed.is_some());
    trial.reaction_replay = Some(replay);

    let mut lines = Vec::new();
    let action_result = run_inner_command(&mut trial, command, &mut rng, &mut lines);
    let Some(replay) = trial.reaction_replay.take() else {
        return ExecutionOutcome::Rejected {
            reason: RejectionReason::ReplayMismatch,
        };
    };

    let (pending_opt, all_rolls) = match replay.finish_full(rng) {
        Ok(ok) => ok,
        Err(ReplayError::DiceDiverged) => {
            return ExecutionOutcome::Rejected {
                reason: RejectionReason::DicePrefixDiverged,
            };
        }
        Err(ReplayError::WindowMismatch) => {
            return ExecutionOutcome::Rejected {
                reason: RejectionReason::ReplayMismatch,
            };
        }
    };

    if let Some((window, frozen_prefix)) = pending_opt {
        let internal_window = InternalReactionWindow::from_reaction_window(&window);
        let notice = internal_window.to_public_notice();
        let prompt = internal_window.prompt();
        let continuation = PendingContinuationState {
            schema_version: CONTINUATION_SCHEMA_VERSION,
            command: command.clone(),
            seed,
            nonce,
            choices,
            rolls: frozen_prefix.into_iter().map(Into::into).collect(),
            window: internal_window,
        };
        return ExecutionOutcome::Pending {
            continuation,
            notice,
            prompt,
        };
    }

    if let Err(err) = action_result {
        return ExecutionOutcome::Rejected { reason: err };
    }

    trial.log.extend(lines.iter().cloned());
    let resource_deltas = compute_resource_deltas(original_state, &trial);
    let events = build_events(command, reaction_event.as_ref(), &lines);
    let dice_rolls = all_rolls.into_iter().map(Into::into).collect();

    ExecutionOutcome::Settled {
        next_state: trial,
        resource_deltas,
        events,
        dice_rolls,
    }
}

fn run_inner_command(
    state: &mut EncounterState,
    command: &MemoryCommand,
    rng: &mut dyn crate::dice::DiceRng,
    lines: &mut Vec<String>,
) -> std::result::Result<(), RejectionReason> {
    match command {
        MemoryCommand::Attack(req) => {
            let attacker = canonical_name(state, &req.attacker)
                .map_err(|_| RejectionReason::UnknownCombatant)?;
            if let Err(err) = check_action_turn(state, &attacker, false, lines) {
                let text = format!("{err:#}");
                if text.contains("turn") {
                    return Err(RejectionReason::NotYourTurn);
                }
                return Err(RejectionReason::RuleRefused { detail: text });
            }
            let target = canonical_name(state, &req.target)
                .map_err(|_| RejectionReason::UnknownCombatant)?;
            if req.unarmed {
                let options = UnarmedOptions {
                    advantage: req.adv,
                    disadvantage: req.dis,
                    no_reactions: req.no_reactions,
                    nonlethal: req.nonlethal,
                    one: req.one,
                    use_bi: req.use_bi,
                    use_inspiration: req.use_inspiration,
                };
                return engine::attack_unarmed(state, &attacker, &target, &options, rng, lines)
                    .map_err(|err| RejectionReason::RuleRefused {
                        detail: format!("{err:#}"),
                    });
            }
            let Some(attack) = req.attack.as_ref() else {
                return Err(RejectionReason::InvalidCommand {
                    reason: "attack requires an attack id/name unless unarmed is true".to_string(),
                });
            };
            if req.offhand {
                let options = AttackOptions {
                    advantage: req.adv,
                    disadvantage: req.dis,
                    multi: false,
                    no_reactions: req.no_reactions,
                    nonlethal: req.nonlethal,
                    use_bi: req.use_bi,
                    use_inspiration: req.use_inspiration,
                };
                return engine::attack_offhand_with_options(
                    state, &attacker, &target, attack, &options, rng, lines,
                )
                .map_err(|err| RejectionReason::RuleRefused {
                    detail: format!("{err:#}"),
                });
            }
            if req.adjacent {
                let options = AttackOptions {
                    advantage: req.adv,
                    disadvantage: req.dis,
                    multi: false,
                    no_reactions: req.no_reactions,
                    nonlethal: req.nonlethal,
                    use_bi: req.use_bi,
                    use_inspiration: req.use_inspiration,
                };
                return engine::attack_adjacent_with_options(
                    state, &attacker, &target, attack, &options, rng, lines,
                )
                .map_err(|err| RejectionReason::RuleRefused {
                    detail: format!("{err:#}"),
                });
            }
            let options = AttackOptions {
                advantage: req.adv,
                disadvantage: req.dis,
                multi: req.multi,
                no_reactions: req.no_reactions,
                nonlethal: req.nonlethal,
                use_bi: req.use_bi,
                use_inspiration: req.use_inspiration,
            };
            if req.one {
                engine::attack_one(state, &attacker, &target, attack, &options, rng, lines)
            } else {
                engine::attack(state, &attacker, &target, attack, &options, rng, lines)
            }
            .map_err(|err| RejectionReason::RuleRefused {
                detail: format!("{err:#}"),
            })
        }
        MemoryCommand::Cast(req) => {
            let who =
                canonical_name(state, &req.who).map_err(|_| RejectionReason::UnknownCombatant)?;
            if let Err(err) = check_turn(state, &who, &req.ability, false, lines) {
                let text = format!("{err:#}");
                if text.contains("turn") {
                    return Err(RejectionReason::NotYourTurn);
                }
                return Err(RejectionReason::RuleRefused { detail: text });
            }
            let options = UseOptions {
                targets: req.targets.clone(),
                option: req.option,
                slot_level: req.slot,
                material: req.material.clone(),
                ignore_components: req.ignore_components,
                advantage: req.adv,
                disadvantage: req.dis,
                no_reactions: req.no_reactions,
                nonlethal: req.nonlethal,
                zone: ZoneCastOptions {
                    exempt: req.exempt.clone(),
                    unanchored: req.unanchored,
                    ring: req.ring,
                    side: req.side,
                    facing: req.facing,
                },
                no_legendary_resist: req.no_legendary_resist,
                use_legendary_resist: req.use_legendary_resist,
                sustain: req.sustain,
                amount: req.amount,
                metamagic: req.metamagic,
                scroll: req.scroll,
            };
            state.nonlethal_request = req.nonlethal;
            engine::use_ability_with_manual_confirmation(
                state,
                &who,
                &req.ability,
                &options,
                req.confirm_manual,
                rng,
                lines,
            )
            .map_err(|err| RejectionReason::RuleRefused {
                detail: format!("{err:#}"),
            })
        }
        MemoryCommand::RespondReaction { .. } => Err(RejectionReason::InvalidContinuation),
    }
}

fn format_position(combatant: &crate::state::CombatantState) -> String {
    match combatant.cell() {
        Some([x, y]) => format!("({x},{y})"),
        None => combatant.zone.clone(),
    }
}

fn compute_resource_deltas(before: &EncounterState, after: &EncounterState) -> Vec<ResourceDelta> {
    let mut deltas = Vec::new();
    for after_c in &after.combatants {
        let Some(before_c) = before.combatants.iter().find(|c| c.name == after_c.name) else {
            continue;
        };
        let hp_delta = after_c.hp - before_c.hp;
        let temp_hp_delta = after_c.temp_hp - before_c.temp_hp;
        let action_used =
            (after_c.action_used != before_c.action_used).then_some(after_c.action_used);
        let bonus_action_used = (after_c.bonus_action_used != before_c.bonus_action_used)
            .then_some(after_c.bonus_action_used);
        let reaction_spent =
            before_c.has_reaction(before.round) && !after_c.has_reaction(after.round);

        let mut pools = BTreeMap::new();
        let all_keys: BTreeSet<&String> = before_c
            .resources
            .keys()
            .chain(after_c.resources.keys())
            .collect();
        for key in all_keys {
            let b_val = before_c.resources.get(key).map_or(0, |r| r.current);
            let a_val = after_c.resources.get(key).map_or(0, |r| r.current);
            let diff = a_val - b_val;
            if diff != 0 {
                pools.insert(key.clone(), diff);
            }
        }

        let before_conds: BTreeSet<&str> = before_c
            .conditions
            .iter()
            .map(|c| c.condition.as_str())
            .collect();
        let after_conds: BTreeSet<&str> = after_c
            .conditions
            .iter()
            .map(|c| c.condition.as_str())
            .collect();
        let conditions_added: Vec<String> = after_conds
            .difference(&before_conds)
            .map(|s| (*s).to_string())
            .collect();
        let conditions_removed: Vec<String> = before_conds
            .difference(&after_conds)
            .map(|s| (*s).to_string())
            .collect();

        let b_pos = format_position(before_c);
        let a_pos = format_position(after_c);
        let position_changed = (b_pos != a_pos).then_some((b_pos, a_pos));

        if hp_delta != 0
            || temp_hp_delta != 0
            || action_used.is_some()
            || bonus_action_used.is_some()
            || reaction_spent
            || !pools.is_empty()
            || !conditions_added.is_empty()
            || !conditions_removed.is_empty()
            || position_changed.is_some()
        {
            deltas.push(ResourceDelta {
                combatant: after_c.name.clone(),
                hp_delta,
                temp_hp_delta,
                action_used,
                bonus_action_used,
                reaction_spent,
                pools,
                conditions_added,
                conditions_removed,
                position_changed,
            });
        }
    }
    deltas
}

fn build_events(
    command: &MemoryCommand,
    reaction_event: Option<&(String, ReactionAnswer)>,
    lines: &[String],
) -> Vec<CombatEvent> {
    let mut events = Vec::new();
    if let Some((actor, answer)) = reaction_event {
        events.push(CombatEvent {
            kind: CombatEventKind::Reaction,
            actor: Some(actor.clone()),
            target: None,
            ability: None,
            detail: match answer {
                ReactionAnswer::Take => format!("{actor} takes the reaction"),
                ReactionAnswer::Pass => format!("{actor} passes on the reaction"),
            },
            is_public: true,
        });
    }
    let (kind, actor, target, ability) = match command {
        MemoryCommand::Attack(req) => (
            CombatEventKind::Attack,
            Some(req.attacker.clone()),
            Some(req.target.clone()),
            req.attack.clone(),
        ),
        MemoryCommand::Cast(req) => (
            CombatEventKind::Cast,
            Some(req.who.clone()),
            req.targets.first().cloned(),
            Some(req.ability.clone()),
        ),
        MemoryCommand::RespondReaction { actor, .. } => {
            (CombatEventKind::Reaction, Some(actor.clone()), None, None)
        }
    };
    for line in lines {
        events.push(CombatEvent {
            kind,
            actor: actor.clone(),
            target: target.clone(),
            ability: ability.clone(),
            detail: line.clone(),
            is_public: true,
        });
    }
    events
}
