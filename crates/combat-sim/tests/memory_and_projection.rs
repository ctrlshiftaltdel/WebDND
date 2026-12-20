//! Phase 1B integration tests covering A1B-1 through A1B-6 and PR #12 regressions.
//!
//! Purely synthetic content and zero persistent save directories.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use combat_sim::content::schema::{Light, Obscurement, Scene};
use combat_sim::content::{ContentRegistry, ContentSources};
use combat_sim::dice::{seeded_rng, DiceRng};
use combat_sim::memory::{
    execute_command, ExecutionContext, ExecutionOutcome, MemoryAttackCommand, MemoryCastCommand,
    MemoryCommand, PendingContinuationState, ReactionAnswer, RecordedDieRoll, RejectionReason,
    CONTINUATION_SCHEMA_VERSION,
};
use combat_sim::projection::{
    project_player_view, AoePreviewQuery, KnowledgeState, PlayerObservationMemory, PlayerViewInput,
    PreviewRequest, ProjectionMode,
};
use combat_sim::space::{AreaShape, Facing, Position};
use combat_sim::state::{ActiveCondition, EncounterState, NewEncounter};
use serde::{Deserialize, Serialize};

fn temp_dir(label: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("webdnd-phase1b-{label}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("library")).expect("create temp library dir");
    dir
}

fn default_attack(attacker: &str, target: &str, attack: Option<&str>) -> MemoryAttackCommand {
    MemoryAttackCommand {
        attacker: attacker.into(),
        target: target.into(),
        attack: attack.map(Into::into),
        adv: false,
        dis: false,
        multi: false,
        nonlethal: false,
        unarmed: false,
        offhand: false,
        adjacent: false,
        one: false,
        use_bi: false,
        use_inspiration: false,
    }
}

fn default_cast(who: &str, ability: &str, targets: Vec<&str>) -> MemoryCastCommand {
    MemoryCastCommand {
        who: who.into(),
        ability: ability.into(),
        targets: targets.into_iter().map(Into::into).collect(),
        option: None,
        slot: None,
        material: None,
        adv: false,
        dis: false,
        nonlethal: false,
        exempt: vec![],
        unanchored: false,
        ring: false,
        side: None,
        facing: None,
        sustain: false,
        amount: None,
        metamagic: None,
        scroll: false,
    }
}

fn load_magic_missile_state(edition: &str) -> EncounterState {
    let dir = temp_dir(&format!("mm-{edition}"));
    let manifest = dir.join("manifest.yaml");
    std::fs::write(
        &manifest,
        format!("name: Phase1B MM {edition}\nruleset: \"{edition}\"\nlibrary: [library]\n"),
    )
    .unwrap();
    let yaml = r#"rules:
  dying_conditions: [unconscious]
  concentration_condition: concentrating
conditions:
  - id: concentrating
  - id: incapacitated
    flags: [incapacitated]
  - id: no-reactions
    flags: [no_reactions]
  - id: unconscious
    implies: [incapacitated]
    flags: [speed_zero]
  - id: shielded
    modifiers: [{applies: ac, effect: bonus, value: 5}]
creatures:
  - id: hero
    name: Hero
    kind: pc
    side: party
    ac: 14
    hp: 40
    speed: {walk: 30}
    prof: 2
    abilities: {str: 16, dex: 14, con: 12, int: 10, wis: 10, cha: 10}
    resources: {spell-slot-1: {max: 2, recharge: long}}
    attacks:
      - {id: sword, name: Sword, kind: melee, ability: str, to_hit: 5, damage: [{dice: "1d8+3", type: slashing}], reach: 5}
    actions:
      - {ref: shield}
  - id: bystander
    name: Bystander
    kind: pc
    side: party
    ac: 12
    hp: 20
    speed: {walk: 30}
    prof: 2
    abilities: {str: 10, dex: 10, con: 10, int: 8, wis: 8, cha: 8}
    resources: {spell-slot-1: {max: 2, recharge: long}}
    features: [{ref: shield}]
  - id: source
    name: Source
    kind: monster
    side: enemy
    ac: 12
    hp: 30
    speed: {walk: 30}
    prof: 2
    abilities: {str: 12, dex: 12, con: 12, int: 10, wis: 10, cha: 12}
    resources: {spell-slot-1: {max: 2, recharge: long}}
    attacks:
      - {id: claw, name: Claw, kind: melee, ability: str, to_hit: 4, damage: [{dice: "1d6+2", type: slashing}], reach: 5}
    features: [{ref: magic-missile}]
scenes:
  - id: zones
    name: Zones
    mode: zones
    zones:
      - {id: alpha}
      - {id: beta}
      - {id: gamma}
    edges:
      - {a: alpha, b: beta, distance: 5}
      - {a: beta, b: gamma, distance: 5}
encounters:
  - id: fight
    scene: zones
    party_zone: alpha
    members:
      - {creature: source, zone: beta}
      - {creature: bystander, zone: gamma}
"#;
    std::fs::write(dir.join("library/all.yaml"), yaml).unwrap();
    let rules = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/combat");
    let registry = ContentSources {
        campaign: Some(manifest),
        libraries: vec![
            rules.join("common"),
            rules.join(edition).join("spells.yaml"),
        ],
        ..Default::default()
    }
    .load()
    .expect("load rules");
    let _ = std::fs::remove_dir_all(&dir);

    let mut state = EncounterState::from_encounter(
        registry,
        &NewEncounter {
            encounter: "fight".into(),
            party: vec!["hero".into()],
            party_zone: None,
            adds: Vec::new(),
            in_lair: false,
        },
    )
    .expect("build encounter");
    let source = state.find_index("Source").unwrap();
    let hero = state.find_index("Hero").unwrap();
    let bystander = state.find_index("Bystander").unwrap();
    state.round = 1;
    state.initiative = vec![source, hero, bystander];
    state.turn = 0;
    state
}

fn load_hit_shield_state(edition: &str) -> EncounterState {
    let dir = temp_dir(&format!("hit-{edition}"));
    let manifest = dir.join("manifest.yaml");
    std::fs::write(
        &manifest,
        format!("name: Phase1B Hit {edition}\nruleset: \"{edition}\"\nlibrary: [library]\n"),
    )
    .unwrap();
    let yaml = r#"rules:
  dying_conditions: [unconscious]
  concentration_condition: concentrating
conditions:
  - id: shielded
    modifiers: [{applies: ac, effect: bonus, value: 5}]
creatures:
  - id: hero
    name: Hero
    kind: pc
    side: party
    ac: 14
    hp: 40
    speed: {walk: 30}
    prof: 2
    abilities: {str: 16, dex: 14, con: 12, int: 10, wis: 10, cha: 10}
    resources: {spell-slot-1: {max: 2, recharge: long}}
    actions:
      - id: shield
        name: Shield
        activation: reaction
        target: {type: self}
        cost: {resource: spell-slot-1, amount: 1}
        triggers:
          - on: on_hit_taken
            reaction: true
            when: {would_miss_with_ac_bonus: 5}
            effects:
              - apply_condition: {condition: shielded, to: self, duration: {until: start_of_source_next_turn}}
  - id: source
    name: Source
    kind: monster
    side: enemy
    ac: 12
    hp: 30
    speed: {walk: 30}
    prof: 2
    abilities: {str: 12, dex: 12, con: 12, int: 10, wis: 10, cha: 12}
    attacks:
      - {id: claw, name: Claw, kind: melee, ability: str, to_hit: 4, damage: [{dice: "1d6+2", type: slashing}], reach: 5}
scenes:
  - id: zones
    name: Zones
    mode: zones
    zones:
      - {id: alpha}
      - {id: beta}
    edges:
      - {a: alpha, b: beta, distance: 5}
encounters:
  - id: fight
    scene: zones
    party_zone: alpha
    members:
      - {creature: source, zone: beta}
"#;
    std::fs::write(dir.join("library/all.yaml"), yaml).unwrap();
    let registry = ContentSources {
        campaign: Some(manifest),
        ..Default::default()
    }
    .load()
    .expect("load rules");
    let _ = std::fs::remove_dir_all(&dir);

    let mut state = EncounterState::from_encounter(
        registry,
        &NewEncounter {
            encounter: "fight".into(),
            party: vec!["hero".into()],
            party_zone: None,
            adds: Vec::new(),
            in_lair: false,
        },
    )
    .expect("build encounter");
    let source = state.find_index("Source").unwrap();
    let hero = state.find_index("Hero").unwrap();
    state.round = 1;
    state.initiative = vec![source, hero];
    state.turn = 0;
    state
}

fn slot(state: &EncounterState, name: &str) -> i32 {
    let idx = state.find_index(name).unwrap();
    state.combatants[idx]
        .resources
        .get("spell-slot-1")
        .map(|r| r.current)
        .unwrap_or(-1)
}

fn hp(state: &EncounterState, name: &str) -> i32 {
    let idx = state.find_index(name).unwrap();
    state.combatants[idx].hp
}

#[derive(Debug, Deserialize)]
struct SharedGridFixture {
    name: String,
    ruleset: String,
    scene: Scene,
    hidden_enemy: SharedHiddenEnemy,
}

#[derive(Debug, Deserialize)]
struct SharedHiddenEnemy {
    id: String,
    name: String,
    appearance: String,
    pos: [i32; 2],
    hp: i32,
}

/// Loads the committed shared YAML fixtures (`paired-door-grid-{a,b}.yaml`)
/// directly so Phase 1B tests exercise the exact artifacts shared with Phase 2.
fn load_paired_grid_state(variant: &str, open_door: bool) -> EncounterState {
    let fixture_file = if variant == "A" {
        "paired-door-grid-a.yaml"
    } else {
        "paired-door-grid-b.yaml"
    };
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/phase1b")
        .join(fixture_file);
    let raw = std::fs::read_to_string(&fixture_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", fixture_path.display()));
    let mut fixture: SharedGridFixture = serde_norway::from_str(&raw)
        .unwrap_or_else(|e| panic!("parse {}: {e}", fixture_path.display()));

    if open_door {
        if let Some(grid) = fixture.scene.grid.as_mut() {
            if let Some(door_cell) = grid.legend.get_mut("D") {
                door_cell.wall = false;
                door_cell.cover = combat_sim::content::schema::Cover::None;
            }
        }
    }

    let scene_yaml = serde_norway::to_string(&fixture.scene).expect("serialize fixture scene");
    let indented_scene: String = scene_yaml
        .lines()
        .enumerate()
        .map(|(i, line)| {
            if i == 0 {
                format!("  - {line}")
            } else {
                format!("    {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    let dir = temp_dir(&format!("grid-{variant}-{open_door}"));
    let manifest = dir.join("manifest.yaml");
    std::fs::write(
        &manifest,
        format!(
            "name: \"{}\"\nruleset: \"{}\"\nlibrary: [library]\n",
            fixture.name, fixture.ruleset
        ),
    )
    .unwrap();

    let enemy = &fixture.hidden_enemy;
    let yaml = format!(
        r#"rules:
  dying_conditions: [unconscious]
conditions:
  - id: unconscious
    flags: [speed_zero]
creatures:
  - id: hero
    name: Hero
    kind: pc
    side: party
    ac: 15
    hp: 30
    speed: {{walk: 30}}
    attacks:
      - {{id: sword, name: Sword, kind: melee, ability: str, to_hit: 5, damage: [{{dice: "1d8+3", type: slashing}}], reach: 5}}
  - id: ally
    name: Ally
    kind: pc
    side: party
    ac: 14
    hp: 24
    speed: {{walk: 30}}
  - id: {enemy_id}
    name: "{enemy_name}"
    appearance: "{appearance}"
    kind: monster
    side: enemy
    ac: 14
    hp: {enemy_hp}
    speed: {{walk: 30}}
scenes:
{indented_scene}
encounters:
  - id: paired
    scene: {scene_id}
    members:
      - {{ creature: {enemy_id}, pos: [{px}, {py}] }}
"#,
        enemy_id = enemy.id,
        enemy_name = enemy.name,
        appearance = enemy.appearance,
        enemy_hp = enemy.hp,
        scene_id = fixture.scene.id,
        px = enemy.pos[0],
        py = enemy.pos[1],
    );
    std::fs::write(dir.join("library/all.yaml"), yaml).unwrap();
    let registry: ContentRegistry = ContentSources {
        campaign: Some(manifest),
        ..Default::default()
    }
    .load()
    .expect("load paired grid");
    let _ = std::fs::remove_dir_all(&dir);

    let mut state = EncounterState::from_encounter(
        registry,
        &NewEncounter {
            encounter: "paired".into(),
            party: vec!["hero".into(), "ally".into()],
            party_zone: None,
            adds: Vec::new(),
            in_lair: false,
        },
    )
    .expect("build paired grid");
    let hero = state.find_index("Hero").unwrap();
    let ally = state.find_index("Ally").unwrap();
    state.combatants[hero].set_cell(1, 1, "public-hall");
    // Ally stands inside the secret room behind the closed door to verify
    // uncontrolled PCs' vision is NEVER merged.
    state.combatants[ally].set_cell(4, 1, "secret-room");
    state.round = 1;
    state
}

fn load_paired_zones_state(variant: &str, door_locked: bool) -> EncounterState {
    let dir = temp_dir(&format!("zones-{variant}-{door_locked}"));
    let manifest = dir.join("manifest.yaml");
    std::fs::write(
        &manifest,
        "name: Paired Zones\nruleset: \"2024\"\nlibrary: [library]\n",
    )
    .unwrap();
    let (enemy_id, enemy_name, appearance, obj_id, obj_name, secret_zone_id, extra_edge, enemy_hp) =
        if variant == "A" {
            (
                "warden_a",
                "Gilded Gargoyle",
                "一座沉默的石像",
                "relic-a",
                "Crimson Lantern",
                "vault-alpha",
                "      - { a: vault-alpha, b: crypt-a, distance: 10 }",
                45,
            )
        } else {
            (
                "warden_b",
                "Shadow Wraith",
                "一团幽暗的雾影",
                "relic-b",
                "Obsidian Mirror",
                "vault-beta",
                "      - { a: vault-beta, b: crypt-b, distance: 15 }",
                82,
            )
        };
    let locked = if door_locked { "true" } else { "false" };
    let yaml = format!(
        r#"rules:
  dying_conditions: [unconscious]
conditions:
  - id: unconscious
    flags: [speed_zero]
creatures:
  - id: hero
    name: Hero
    kind: pc
    side: party
    ac: 15
    hp: 30
    speed: {{walk: 30}}
  - id: ally
    name: Ally
    kind: pc
    side: party
    ac: 14
    hp: 24
    speed: {{walk: 30}}
  - id: {enemy_id}
    name: "{enemy_name}"
    appearance: "{appearance}"
    kind: monster
    side: enemy
    ac: 14
    hp: {enemy_hp}
    speed: {{walk: 30}}
scenes:
  - id: paired-zones
    name: "Observatory Wing"
    mode: zones
    light: bright
    zones:
      - {{ id: hall, name: "Main Hall" }}
      - {{ id: {secret_zone_id}, name: "Sealed Vault" }}
      - {{ id: crypt-a, name: "Inner Crypt" }}
      - {{ id: crypt-b, name: "Deep Crypt" }}
    edges:
      - {{ a: hall, b: {secret_zone_id}, distance: 10, door: {{ locked: {locked} }} }}
{extra_edge}
    objects:
      - {{ id: public-desk, zone: hall, name: "Star Chart" }}
      - {{ id: {obj_id}, zone: {secret_zone_id}, name: "{obj_name}" }}
encounters:
  - id: paired-z
    scene: paired-zones
    party_zone: hall
    members:
      - {{ creature: {enemy_id}, zone: {secret_zone_id} }}
"#
    );
    std::fs::write(dir.join("library/all.yaml"), yaml).unwrap();
    let registry: ContentRegistry = ContentSources {
        campaign: Some(manifest),
        ..Default::default()
    }
    .load()
    .expect("load paired zones");
    let _ = std::fs::remove_dir_all(&dir);

    let mut state = EncounterState::from_encounter(
        registry,
        &NewEncounter {
            encounter: "paired-z".into(),
            party: vec!["hero".into(), "ally".into()],
            party_zone: Some("hall".into()),
            adds: Vec::new(),
            in_lair: false,
        },
    )
    .expect("build paired zones");
    let ally = state.find_index("Ally").unwrap();
    state.combatants[ally].set_zone(secret_zone_id);
    state.round = 1;
    state
}

#[test]
fn a1b_1_zero_file_io_boundary_and_three_outcomes() {
    let memory_src = include_str!("../src/memory.rs");
    let projection_src = include_str!("../src/projection.rs");
    for src in [memory_src, projection_src] {
        assert!(!src.contains("std::fs"), "must not import std::fs");
        assert!(!src.contains("File::open"), "must not open files");
        assert!(
            !src.contains("PlayerMask::load"),
            "must not load identified.yaml"
        );
        assert!(!src.contains("append_roll"), "must not write rolls.log");
        assert!(
            !src.contains("guards::acquire"),
            "must not acquire file locks"
        );
    }

    let state = load_magic_missile_state("2024");
    let before = state.clone();

    // 1. Pending
    let cast = MemoryCommand::Cast(default_cast("Source", "magic-missile", vec!["Hero"]));
    let pending = match execute_command(&state, None, &cast, &ExecutionContext::seeded(21)) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(state, before, "input state must never mutate");

    // 2. Settled
    let respond = MemoryCommand::RespondReaction {
        reaction_id: pending.window.id.clone(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Take,
    };
    match execute_command(
        &state,
        Some(&pending),
        &respond,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Settled {
            next_state,
            resource_deltas,
            events,
            ..
        } => {
            assert_eq!(hp(&next_state, "Hero"), 40);
            assert!(!resource_deltas.is_empty());
            assert!(!events.is_empty());
        }
        other => panic!("expected Settled, got {other:?}"),
    }
    assert_eq!(state, before, "input state must never mutate on Settled");

    // 3. Rejected
    let invalid = MemoryCommand::Attack(default_attack("Source", "Hero", None));
    match execute_command(&state, None, &invalid, &ExecutionContext::seeded(1)) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason.code(), "invalid_command");
        }
        other => panic!("expected Rejected, got {other:?}"),
    }
    assert_eq!(state, before, "input state must never mutate on Rejected");
}

#[test]
fn a1b_2_magic_missile_shield_both_editions_take_and_pass() {
    for edition in ["2014", "2024"] {
        let state = load_magic_missile_state(edition);
        let cast = MemoryCommand::Cast(default_cast("Source", "magic-missile", vec!["Hero"]));

        let (cont, notice) =
            match execute_command(&state, None, &cast, &ExecutionContext::seeded(21)) {
                ExecutionOutcome::Pending {
                    continuation,
                    notice,
                    ..
                } => (continuation, notice),
                other => panic!("{edition}: expected Pending, got {other:?}"),
            };
        assert!(
            cont.rolls.is_empty(),
            "{edition}: pending dice prefix empty"
        );
        assert_eq!(notice.who, "Hero");
        assert_eq!(notice.reaction, "Shield");
        assert_eq!(hp(&state, "Hero"), 40);
        assert_eq!(slot(&state, "Hero"), 2);
        assert_eq!(slot(&state, "Source"), 2);
        assert!(state.combatants[state.find_index("Hero").unwrap()].has_reaction(state.round));

        // Take Shield
        let take = MemoryCommand::RespondReaction {
            reaction_id: notice.id.clone(),
            actor: "Hero".into(),
            choice: ReactionAnswer::Take,
        };
        let (next_take, deltas_take) =
            match execute_command(&state, Some(&cont), &take, &ExecutionContext::random()) {
                ExecutionOutcome::Settled {
                    next_state,
                    resource_deltas,
                    ..
                } => (next_state, resource_deltas),
                other => panic!("{edition} take: expected Settled, got {other:?}"),
            };
        assert_eq!(hp(&next_take, "Hero"), 40, "{edition}: immune to missiles");
        assert_eq!(slot(&next_take, "Hero"), 1, "{edition}: Hero spent 1 slot");
        assert_eq!(
            slot(&next_take, "Source"),
            1,
            "{edition}: Source spent 1 slot"
        );
        assert!(!next_take.combatants[next_take.find_index("Hero").unwrap()]
            .has_reaction(next_take.round));
        assert!(deltas_take
            .iter()
            .any(|d| d.combatant == "Hero" && d.reaction_spent));

        // Pass Shield
        let pass = MemoryCommand::RespondReaction {
            reaction_id: notice.id,
            actor: "Hero".into(),
            choice: ReactionAnswer::Pass,
        };
        let next_pass =
            match execute_command(&state, Some(&cont), &pass, &ExecutionContext::random()) {
                ExecutionOutcome::Settled { next_state, .. } => next_state,
                other => panic!("{edition} pass: expected Settled, got {other:?}"),
            };
        assert!(
            (25..=34).contains(&hp(&next_pass, "Hero")),
            "{edition}: took 3 darts, hp={}",
            hp(&next_pass, "Hero")
        );
        assert_eq!(slot(&next_pass, "Hero"), 2, "{edition}: Hero kept slot");
        assert_eq!(
            slot(&next_pass, "Source"),
            1,
            "{edition}: Source spent 1 slot"
        );
        assert!(next_pass.combatants[next_pass.find_index("Hero").unwrap()]
            .has_reaction(next_pass.round));
    }
}

#[test]
fn a1b_3_hit_reaction_serialize_resume_and_multi_target_second_window() {
    // Part A: Hit reaction freezes original attack d20 and resumes across serialization.
    let hit_seed = (1..200u64)
        .find(|s| (10..15).contains(&seeded_rng(*s).roll_die(20)))
        .expect("find seed hitting AC 14 with Shield margin");
    let mut expected_rng = seeded_rng(hit_seed);
    let expected_hit = expected_rng.roll_die(20);
    let expected_damage = expected_rng.roll_die(6) as i32 + 2;

    for edition in ["2014", "2024"] {
        let state = load_hit_shield_state(edition);
        let attack = MemoryCommand::Attack(default_attack("Source", "Hero", Some("claw")));
        let cont = match execute_command(
            &state,
            None,
            &attack,
            &ExecutionContext::with_seed_and_nonce(Some(hit_seed), 0x1234),
        ) {
            ExecutionOutcome::Pending { continuation, .. } => continuation,
            other => panic!("{edition}: expected Pending, got {other:?}"),
        };
        assert_eq!(cont.rolls.len(), 1);
        assert_eq!(cont.rolls[0].sides, 20);
        assert_eq!(cont.rolls[0].value, expected_hit);

        // Simulate cross-process persistence & reload.
        let json = cont.to_json().expect("serialize continuation");
        let restored =
            PendingContinuationState::from_json(&json).expect("deserialize continuation");
        assert_eq!(restored, *cont);

        let pass = MemoryCommand::RespondReaction {
            reaction_id: restored.window.id.clone(),
            actor: "Hero".into(),
            choice: ReactionAnswer::Pass,
        };
        match execute_command(
            &state,
            Some(&restored),
            &pass,
            &ExecutionContext::seeded(999),
        ) {
            ExecutionOutcome::Settled {
                next_state,
                dice_rolls,
                ..
            } => {
                assert_eq!(
                    dice_rolls[0].value, expected_hit,
                    "must keep original hit die"
                );
                assert_eq!(hp(&next_state, "Hero"), 40 - expected_damage);
                assert_eq!(slot(&next_state, "Hero"), 2);
            }
            other => panic!("{edition}: expected Settled on resume, got {other:?}"),
        }
    }

    // Part B: Multi-target Magic Missile pauses at second window without committing first choice.
    let state = load_magic_missile_state("2024");
    let cast = MemoryCommand::Cast(default_cast(
        "Source",
        "magic-missile",
        vec!["Hero", "Hero", "Bystander"],
    ));
    let first = match execute_command(&state, None, &cast, &ExecutionContext::seeded(21)) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected first Pending, got {other:?}"),
    };
    assert_eq!(first.window.who, "Hero");

    let answer_first = MemoryCommand::RespondReaction {
        reaction_id: first.window.id.clone(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Take,
    };
    let second = match execute_command(
        &state,
        Some(&first),
        &answer_first,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected second Pending, got {other:?}"),
    };
    assert_ne!(second.window.id, first.window.id);
    assert_eq!(second.window.who, "Bystander");
    assert!(second.rolls.is_empty());
    assert_eq!(
        slot(&state, "Hero"),
        2,
        "not committed before all windows answered"
    );
    assert_eq!(
        slot(&state, "Source"),
        2,
        "not committed before all windows answered"
    );

    // First window cannot be answered again now that we are on window 2.
    match execute_command(
        &state,
        Some(&second),
        &answer_first,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::ReactionAlreadyAnswered);
        }
        other => panic!("expected ReactionAlreadyAnswered, got {other:?}"),
    }

    let answer_second = MemoryCommand::RespondReaction {
        reaction_id: second.window.id.clone(),
        actor: "Bystander".into(),
        choice: ReactionAnswer::Pass,
    };
    match execute_command(
        &state,
        Some(&second),
        &answer_second,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Settled { next_state, .. } => {
            assert_eq!(hp(&next_state, "Hero"), 40);
            assert!((15..=18).contains(&hp(&next_state, "Bystander")));
            assert_eq!(slot(&next_state, "Hero"), 1);
            assert_eq!(slot(&next_state, "Bystander"), 2);
            assert_eq!(slot(&next_state, "Source"), 1);
        }
        other => panic!("expected Settled, got {other:?}"),
    }
}

#[test]
fn a1b_4_rejections_preserve_state_and_omit_sensitive_details() {
    let state = load_hit_shield_state("2024");
    let before = state.clone();
    let hit_seed = (1..200u64)
        .find(|s| (10..15).contains(&seeded_rng(*s).roll_die(20)))
        .unwrap();
    let attack = MemoryCommand::Attack(default_attack("Source", "Hero", Some("claw")));
    let cont = match execute_command(
        &state,
        None,
        &attack,
        &ExecutionContext::with_seed_and_nonce(Some(hit_seed), 0xbeef),
    ) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected Pending, got {other:?}"),
    };

    // Wrong window id
    let wrong_win = MemoryCommand::RespondReaction {
        reaction_id: "0000000000000000-9".into(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Take,
    };
    match execute_command(&state, Some(&cont), &wrong_win, &ExecutionContext::random()) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::WrongReactionWindow);
            assert!(!reason.public_message().contains(&cont.window.context));
        }
        other => panic!("expected WrongReactionWindow, got {other:?}"),
    }

    // Wrong actor
    let wrong_actor = MemoryCommand::RespondReaction {
        reaction_id: cont.window.id.clone(),
        actor: "Source".into(),
        choice: ReactionAnswer::Take,
    };
    match execute_command(
        &state,
        Some(&cont),
        &wrong_actor,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => assert_eq!(reason, RejectionReason::WrongActor),
        other => panic!("expected WrongActor, got {other:?}"),
    }

    // Tampered dice prefix (out of range value)
    let mut bad_dice = (*cont).clone();
    bad_dice.rolls[0].value = 99;
    let ok_answer = MemoryCommand::RespondReaction {
        reaction_id: cont.window.id.clone(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Pass,
    };
    match execute_command(
        &state,
        Some(&bad_dice),
        &ok_answer,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::DicePrefixDiverged)
        }
        other => panic!("expected DicePrefixDiverged, got {other:?}"),
    }

    // Tampered dice side mismatch during replay
    let mut bad_sides = (*cont).clone();
    bad_sides.rolls[0].sides = 6;
    bad_sides.rolls[0].value = 3;
    match execute_command(
        &state,
        Some(&bad_sides),
        &ok_answer,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::DicePrefixDiverged)
        }
        other => panic!("expected DicePrefixDiverged on side mismatch, got {other:?}"),
    }

    // Tampered internal window context -> ReplayMismatch
    let mut bad_ctx = (*cont).clone();
    bad_ctx.window.context = "tampered-secret-context".into();
    match execute_command(
        &state,
        Some(&bad_ctx),
        &ok_answer,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::ReplayMismatch);
            assert!(!reason.public_message().contains("tampered-secret-context"));
        }
        other => panic!("expected ReplayMismatch, got {other:?}"),
    }

    // Bad continuation schema version
    let mut bad_schema = (*cont).clone();
    bad_schema.schema_version = CONTINUATION_SCHEMA_VERSION + 10;
    match execute_command(
        &state,
        Some(&bad_schema),
        &ok_answer,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::InvalidContinuation)
        }
        other => panic!("expected InvalidContinuation, got {other:?}"),
    }

    // Out-of-turn command
    let mut oot_atk = default_attack("Hero", "Source", None);
    oot_atk.unarmed = true;
    match execute_command(
        &state,
        None,
        &MemoryCommand::Attack(oot_atk),
        &ExecutionContext::seeded(1),
    ) {
        ExecutionOutcome::Rejected { reason } => assert_eq!(reason, RejectionReason::NotYourTurn),
        other => panic!("expected NotYourTurn, got {other:?}"),
    }

    // Unknown combatant
    let unknown = MemoryCommand::Attack(default_attack("Source", "Ghost", Some("claw")));
    match execute_command(&state, None, &unknown, &ExecutionContext::seeded(1)) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::UnknownCombatant)
        }
        other => panic!("expected UnknownCombatant, got {other:?}"),
    }

    assert_eq!(state, before, "state must remain completely untouched");
}

#[test]
fn a1b_5_and_a1b_6_paired_grid_and_zones_three_state_projection() {
    let controlled_hero: BTreeSet<String> = ["Hero".to_string()].into_iter().collect();
    let empty_mem = PlayerObservationMemory::default();

    // --- Grid double-blind test before opening door (loaded from committed YAML fixtures) ---
    let grid_a = load_paired_grid_state("A", false);
    let grid_b = load_paired_grid_state("B", false);

    let preview_req = PreviewRequest {
        actor: Some("Hero".into()),
        move_budget_ft: Some(30),
        path_to: Some(Position::Cell { x: 5, y: 1 }),
        aoe: Some(AoePreviewQuery {
            shape: AreaShape::Sphere,
            origin: Position::Cell { x: 2, y: 1 },
            radius_ft: 20,
            facing: None,
            width_ft: None,
        }),
    };

    let view_a = project_player_view(&PlayerViewInput {
        state: &grid_a,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: Some(&preview_req),
        events: &[],
    });
    let view_b = project_player_view(&PlayerViewInput {
        state: &grid_b,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: Some(&preview_req),
        events: &[],
    });

    assert_eq!(view_a.mode, ProjectionMode::Grid);
    assert_eq!(
        serde_json::to_value(&view_a).unwrap(),
        serde_json::to_value(&view_b).unwrap(),
        "paired grid projections must be byte-equivalent before new perception"
    );
    // Hero must NOT inherit Ally's vision inside the secret room.
    assert_eq!(view_a.combatants.len(), 1, "only Hero visible");
    assert!(
        view_a.previews.as_ref().unwrap().path.is_empty(),
        "cannot preview path into unexplored room"
    );
    assert_eq!(
        view_a
            .cells
            .iter()
            .find(|c| c.x == 5 && c.y == 1)
            .unwrap()
            .knowledge,
        KnowledgeState::Unexplored
    );
    let raw_json_a = serde_json::to_string(&view_a).unwrap();
    assert!(!raw_json_a.contains("Gilded Gargoyle"));
    assert!(!raw_json_a.contains("Crimson Lantern"));
    assert!(!raw_json_a.contains("secret-relic-a"));

    // --- Open the door: perception changes reveal hidden enemy & object ---
    let grid_a_open = load_paired_grid_state("A", true);
    let grid_b_open = load_paired_grid_state("B", true);
    let view_a_open = project_player_view(&PlayerViewInput {
        state: &grid_a_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let view_b_open = project_player_view(&PlayerViewInput {
        state: &grid_b_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert_ne!(
        serde_json::to_value(&view_a_open).unwrap(),
        serde_json::to_value(&view_b_open).unwrap(),
        "opening door must reveal differences"
    );
    let open_json_a = serde_json::to_string(&view_a_open).unwrap();
    assert!(open_json_a.contains("Crimson Lantern"));
    assert!(
        !open_json_a.contains("Gilded Gargoyle"),
        "unidentified enemy must be masked"
    );
    assert!(open_json_a.contains("一座沉默的石像"));
    let enemy_entry = view_a_open
        .combatants
        .iter()
        .find(|c| !c.is_controlled && c.unidentified)
        .expect("masked enemy visible");
    assert!(enemy_entry.hp.is_none(), "must not expose enemy exact HP");
    assert!(enemy_entry.max_hp.is_none());
    assert!(enemy_entry.resources.is_empty());

    // --- Commit observation delta, close door, mutate secret room ---
    let mut mem = PlayerObservationMemory::default();
    mem.apply(&view_a_open.observation_delta);
    let mut grid_a_reclosed = load_paired_grid_state("A", false);
    let enemy_idx = grid_a_reclosed.find_index("Gilded Gargoyle").unwrap();
    grid_a_reclosed.combatants[enemy_idx].set_cell(5, 2, "secret-room");
    let scene_mut = Arc::make_mut(grid_a_reclosed.scene.as_mut().unwrap());
    scene_mut.objects.retain(|o| o.id != "secret-relic-a");

    let view_reclosed = project_player_view(&PlayerViewInput {
        state: &grid_a_reclosed,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let remembered_cell = view_reclosed
        .cells
        .iter()
        .find(|c| c.x == 5 && c.y == 1)
        .unwrap();
    assert_eq!(remembered_cell.knowledge, KnowledgeState::ExploredUnseen);
    assert!(
        remembered_cell.objects.is_empty(),
        "ExploredUnseen must not expose live objects"
    );
    assert!(
        view_reclosed.combatants.iter().all(|c| c.is_controlled),
        "enemy behind reclosed door must not appear"
    );

    // --- ToTM Zones double-blind test before unlocking door ---
    let zones_a = load_paired_zones_state("A", true);
    let zones_b = load_paired_zones_state("B", true);
    let zview_a = project_player_view(&PlayerViewInput {
        state: &zones_a,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let zview_b = project_player_view(&PlayerViewInput {
        state: &zones_b,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert_eq!(zview_a.mode, ProjectionMode::Zones);
    assert_eq!(
        serde_json::to_value(&zview_a).unwrap(),
        serde_json::to_value(&zview_b).unwrap(),
        "paired ToTM projections must be identical behind a locked door"
    );
    assert_eq!(
        zview_a.zones.len(),
        1,
        "only hall visible; sealed vault and crypts omitted"
    );
    assert!(
        zview_a.edges.is_empty(),
        "must not leak connection into unknown sealed vault"
    );

    // Unlock door -> ToTM projections now differ and reveal sealed vault.
    let zones_a_open = load_paired_zones_state("A", false);
    let zview_a_open = project_player_view(&PlayerViewInput {
        state: &zones_a_open,
        controlled_combatants: controlled_hero,
        identified_ids: ["warden_a".to_string()].into_iter().collect(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(zview_a_open.zones.iter().any(|z| z.id == "vault-alpha"));
    assert!(
        zview_a_open
            .combatants
            .iter()
            .any(|c| c.display_name == "Gilded Gargoyle" && !c.unidentified && c.hp.is_none()),
        "identified enemy shows real name but still hides exact HP"
    );
}

// ============================================================================
// PR #12 Review Regression Tests (#1 – #7)
// ============================================================================

/// Regression #1 (P1): Multi-target settlement must not leak unseen target
/// damage, enemy resource pool spends, or die faces, must emit standalone
/// reaction events, and `RejectionReason::public_message()` must stay sanitized.
#[test]
fn pr12_reg1_multi_target_events_and_sanitized_public_messages() {
    let state = load_magic_missile_state("2024");
    let cast = MemoryCommand::Cast(default_cast(
        "Source",
        "magic-missile",
        vec!["Hero", "Hero", "Bystander"],
    ));

    let first = match execute_command(&state, None, &cast, &ExecutionContext::seeded(21)) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected first Pending, got {other:?}"),
    };

    // PendingReactionExists::public_message() must not leak reactor or reaction name.
    match execute_command(&state, Some(&first), &cast, &ExecutionContext::seeded(21)) {
        ExecutionOutcome::Rejected { reason } => {
            let msg = reason.public_message();
            assert!(!msg.contains("Hero"), "leaked reactor name: {msg}");
            assert!(!msg.contains("Shield"), "leaked reaction name: {msg}");
        }
        other => panic!("expected PendingReactionExists, got {other:?}"),
    }

    // RuleRefused::public_message() must not echo raw engine error chains.
    let bad_spell = MemoryCommand::Cast(default_cast(
        "Source",
        "secret-internal-spell-xyz",
        vec!["Hero"],
    ));
    match execute_command(&state, None, &bad_spell, &ExecutionContext::seeded(1)) {
        ExecutionOutcome::Rejected { reason } => {
            let msg = reason.public_message();
            assert!(
                !msg.contains("secret-internal-spell-xyz"),
                "leaked raw spell error: {msg}"
            );
        }
        other => panic!("expected RuleRefused, got {other:?}"),
    }

    // Hero takes Shield, Bystander passes -> settles.
    let second = match execute_command(
        &state,
        Some(&first),
        &MemoryCommand::RespondReaction {
            reaction_id: first.window.id.clone(),
            actor: "Hero".into(),
            choice: ReactionAnswer::Take,
        },
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected second Pending, got {other:?}"),
    };

    let (next_state, settled_events) = match execute_command(
        &state,
        Some(&second),
        &MemoryCommand::RespondReaction {
            reaction_id: second.window.id.clone(),
            actor: "Bystander".into(),
            choice: ReactionAnswer::Pass,
        },
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Settled {
            next_state, events, ..
        } => (next_state, events),
        other => panic!("expected Settled, got {other:?}"),
    };

    let empty_mem = PlayerObservationMemory::default();

    // Project real Settled.events for Hero-only (Hero is in alpha; Source in beta; Bystander in gamma).
    let hero_view = project_player_view(&PlayerViewInput {
        state: &next_state,
        controlled_combatants: ["Hero".to_string()].into_iter().collect(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &settled_events,
    });
    let hero_ev_json = serde_json::to_string(&hero_view.events).unwrap();
    assert!(
        !hero_ev_json.contains("spell-slot-1"),
        "leaked enemy slot spend: {hero_ev_json}"
    );
    assert!(
        !hero_ev_json.contains("d4("),
        "leaked raw die faces: {hero_ev_json}"
    );
    assert!(
        !hero_ev_json.contains("Bystander"),
        "leaked unseen Bystander: {hero_ev_json}"
    );
    assert!(
        !hero_ev_json.contains("damage"),
        "leaked unseen Bystander damage: {hero_ev_json}"
    );
    assert!(
        hero_view
            .events
            .iter()
            .any(|e| e.kind == "reaction" && e.detail.contains("Hero uses Shield")),
        "missing standalone Hero reaction event: {:?}",
        hero_view.events
    );

    // Project real Settled.events for Bystander-only.
    let bystander_view = project_player_view(&PlayerViewInput {
        state: &next_state,
        controlled_combatants: ["Bystander".to_string()].into_iter().collect(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &settled_events,
    });
    let bys_ev_json = serde_json::to_string(&bystander_view.events).unwrap();
    assert!(
        !bys_ev_json.contains("spell-slot-1"),
        "leaked enemy slot spend to Bystander: {bys_ev_json}"
    );
    assert!(
        !bys_ev_json.contains("d4("),
        "leaked raw die faces to Bystander: {bys_ev_json}"
    );
    assert!(
        bystander_view
            .events
            .iter()
            .any(|e| e.kind == "reaction" && e.detail.contains("Bystander declines Shield")),
        "missing Bystander own declined reaction event: {:?}",
        bystander_view.events
    );
    assert!(
        bystander_view
            .events
            .iter()
            .any(|e| e.kind == "damage" && e.detail.contains("Bystander takes")),
        "missing Bystander damage event: {:?}",
        bystander_view.events
    );
}

/// Regression #2 (P1): Truncating, appending, or mutating (even in-range) the
/// frozen dice prefix must be rejected with `DicePrefixDiverged`.
#[test]
fn pr12_reg2_frozen_dice_prefix_truncation_append_and_mutation_rejected() {
    let state = load_hit_shield_state("2024");
    let before = state.clone();
    let attack = MemoryCommand::Attack(default_attack("Source", "Hero", Some("claw")));
    // Seed 3 hits AC 14 with attack roll 13 (+4 = 17, Shieldable).
    let hit_seed = 3u64;
    let cont = match execute_command(
        &state,
        None,
        &attack,
        &ExecutionContext::with_seed_and_nonce(Some(hit_seed), 0x1234),
    ) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected Pending for seed {hit_seed}, got {other:?}"),
    };
    assert_eq!(cont.window.rolls_used, 1);
    assert_eq!(cont.rolls.len(), 1);

    let pass = MemoryCommand::RespondReaction {
        reaction_id: cont.window.id.clone(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Pass,
    };

    // 1. Truncated prefix (rolls cleared).
    let mut truncated = (*cont).clone();
    truncated.rolls.clear();
    match execute_command(&state, Some(&truncated), &pass, &ExecutionContext::random()) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::DicePrefixDiverged)
        }
        other => panic!("truncated rolls must fail with DicePrefixDiverged, got {other:?}"),
    }

    // 2. Appended extra roll (would hijack damage roll if unchecked).
    let mut appended = (*cont).clone();
    appended.rolls.push(RecordedDieRoll { sides: 6, value: 6 });
    match execute_command(&state, Some(&appended), &pass, &ExecutionContext::random()) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::DicePrefixDiverged)
        }
        other => panic!("appended rolls must fail with DicePrefixDiverged, got {other:?}"),
    }

    // 3. In-range mutated attack die value (e.g. 13 -> 12) must fail seeded verification.
    let mut mutated = (*cont).clone();
    mutated.rolls[0].value = if mutated.rolls[0].value == 12 { 13 } else { 12 };
    match execute_command(&state, Some(&mutated), &pass, &ExecutionContext::random()) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::DicePrefixDiverged)
        }
        other => panic!("in-range mutated roll must fail with DicePrefixDiverged, got {other:?}"),
    }

    // 4. Non-empty prefix attached to zero-roll Magic Missile window.
    let mm_state = load_magic_missile_state("2024");
    let mm_cast = MemoryCommand::Cast(default_cast("Source", "magic-missile", vec!["Hero"]));
    let mm_cont = match execute_command(&mm_state, None, &mm_cast, &ExecutionContext::seeded(21)) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected Pending, got {other:?}"),
    };
    assert_eq!(mm_cont.window.rolls_used, 0);
    let mut mm_injected = (*mm_cont).clone();
    mm_injected
        .rolls
        .push(RecordedDieRoll { sides: 4, value: 4 });
    let mm_pass = MemoryCommand::RespondReaction {
        reaction_id: mm_cont.window.id.clone(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Pass,
    };
    match execute_command(
        &mm_state,
        Some(&mm_injected),
        &mm_pass,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Rejected { reason } => {
            assert_eq!(reason, RejectionReason::DicePrefixDiverged)
        }
        other => panic!("injected roll on zero-roll window must fail, got {other:?}"),
    }

    assert_eq!(state, before, "input state must remain untouched");
}

/// Regression #3 (P1): Off-screen door closing or ToTM edge deletion must NOT
/// leak through movement path/reachable previews or ExploredUnseen snapshots.
#[test]
fn pr12_reg3_offscreen_door_and_edge_changes_do_not_leak() {
    let controlled_hero: BTreeSet<String> = ["Hero".to_string()].into_iter().collect();

    // --- Part A: Grid off-screen door closure in darkness ---
    let grid_open = load_paired_grid_state("A", true);
    let empty_mem = PlayerObservationMemory::default();
    let seen_open = project_player_view(&PlayerViewInput {
        state: &grid_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let mut mem = PlayerObservationMemory::default();
    mem.apply(&seen_open.observation_delta);

    let mut dark_closed = load_paired_grid_state("A", false);
    Arc::make_mut(dark_closed.scene.as_mut().unwrap()).light = Some(Light::Dark);
    dark_closed.rebuild_caches();

    let mut dark_open = load_paired_grid_state("A", true);
    Arc::make_mut(dark_open.scene.as_mut().unwrap()).light = Some(Light::Dark);
    dark_open.rebuild_caches();

    let path_req = PreviewRequest {
        actor: Some("Hero".into()),
        move_budget_ft: Some(30),
        path_to: Some(Position::Cell { x: 5, y: 1 }),
        aoe: None,
    };

    let view_closed = project_player_view(&PlayerViewInput {
        state: &dark_closed,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &mem,
        pending: None,
        preview: Some(&path_req),
        events: &[],
    });
    let view_open = project_player_view(&PlayerViewInput {
        state: &dark_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &mem,
        pending: None,
        preview: Some(&path_req),
        events: &[],
    });

    assert_eq!(
        serde_json::to_value(&view_closed).unwrap(),
        serde_json::to_value(&view_open).unwrap(),
        "off-screen door closure in darkness must not leak via path/reachable previews"
    );
    assert_eq!(
        view_closed.previews.as_ref().unwrap().path.len(),
        4,
        "path preview must follow remembered open door"
    );

    // --- Part B: ToTM off-screen edge deletion ---
    let zones_open = load_paired_zones_state("A", false);
    let zseen = project_player_view(&PlayerViewInput {
        state: &zones_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let mut zmem = PlayerObservationMemory::default();
    zmem.apply(&zseen.observation_delta);
    assert!(zmem
        .edges
        .contains_key(&("hall".to_string(), "vault-alpha".to_string())));

    // Move Hero to crypt-b (disconnected from hall and vault-alpha).
    let mut zones_intact = load_paired_zones_state("A", false);
    let hero_idx = zones_intact.find_index("Hero").unwrap();
    zones_intact.combatants[hero_idx].set_zone("crypt-b");

    let mut zones_deleted_edge = zones_intact.clone();
    Arc::make_mut(zones_deleted_edge.scene.as_mut().unwrap())
        .edges
        .retain(|e| !(e.a == "hall" && e.b == "vault-alpha"));
    zones_deleted_edge.rebuild_caches();

    let zview_intact = project_player_view(&PlayerViewInput {
        state: &zones_intact,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &zmem,
        pending: None,
        preview: None,
        events: &[],
    });
    let zview_deleted = project_player_view(&PlayerViewInput {
        state: &zones_deleted_edge,
        controlled_combatants: controlled_hero,
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &zmem,
        pending: None,
        preview: None,
        events: &[],
    });

    assert_eq!(
        serde_json::to_value(&zview_intact).unwrap(),
        serde_json::to_value(&zview_deleted).unwrap(),
        "off-screen ToTM edge deletion must not vanish from ExploredUnseen memory"
    );
    assert!(
        zview_deleted.edges.iter().any(|e| e.a == "hall"
            && e.b == "vault-alpha"
            && e.knowledge == KnowledgeState::ExploredUnseen),
        "remembered edge must remain ExploredUnseen"
    );
}

/// Regression #4 (P1): Heavy obscurement and darkness must gate terrain/object
/// visibility and observation deltas, and object tokens must not depend on
/// hidden object array ordering.
#[test]
fn pr12_reg4_perception_rules_and_stable_object_tokens() {
    let controlled_hero: BTreeSet<String> = ["Hero".to_string()].into_iter().collect();
    let empty_mem = PlayerObservationMemory::default();

    // 1. Open Grid A with Heavy Obscurement: (5,1) must NOT be Visible or emit Crimson Lantern.
    let mut heavy_grid = load_paired_grid_state("A", true);
    Arc::make_mut(heavy_grid.scene.as_mut().unwrap()).obscured = Some(Obscurement::Heavy);
    heavy_grid.rebuild_caches();

    let heavy_view = project_player_view(&PlayerViewInput {
        state: &heavy_grid,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let cell_5_1 = heavy_view
        .cells
        .iter()
        .find(|c| c.x == 5 && c.y == 1)
        .unwrap();
    assert_eq!(cell_5_1.knowledge, KnowledgeState::Unexplored);
    assert!(!serde_json::to_string(&heavy_view)
        .unwrap()
        .contains("Crimson Lantern"));
    assert!(
        !heavy_view
            .observation_delta
            .observed_cells
            .iter()
            .any(|c| c.x == 5 && c.y == 1),
        "must not record unseen heavily-obscured cell into observation_delta"
    );

    // 2. Unlocked Zones A with vault-alpha in Darkness: vault-alpha must NOT be Visible.
    let mut dark_zones = load_paired_zones_state("A", false);
    Arc::make_mut(dark_zones.scene.as_mut().unwrap()).zones[1].light = Some(Light::Dark);
    dark_zones.rebuild_caches();

    let dark_zview = project_player_view(&PlayerViewInput {
        state: &dark_zones,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(
        !dark_zview.zones.iter().any(|z| z.id == "vault-alpha"),
        "dark vault-alpha must not be Visible without darkvision"
    );
    assert!(!serde_json::to_string(&dark_zview)
        .unwrap()
        .contains("Crimson Lantern"));
    assert!(dark_zview
        .observation_delta
        .observed_zones
        .iter()
        .all(|z| z.id != "vault-alpha"));

    // 3. Swapping hidden & public objects in scene.objects must not change public tokens.
    let grid_normal = load_paired_grid_state("A", false);
    let mut grid_swapped = load_paired_grid_state("A", false);
    Arc::make_mut(grid_swapped.scene.as_mut().unwrap())
        .objects
        .swap(0, 1);

    let view_normal = project_player_view(&PlayerViewInput {
        state: &grid_normal,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let view_swapped = project_player_view(&PlayerViewInput {
        state: &grid_swapped,
        controlled_combatants: controlled_hero,
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert_eq!(
        serde_json::to_value(&view_normal).unwrap(),
        serde_json::to_value(&view_swapped).unwrap(),
        "reordering hidden objects must not shift public object tokens"
    );
    let public_cell = view_normal
        .cells
        .iter()
        .find(|c| c.x == 1 && c.y == 1)
        .unwrap();
    assert_eq!(public_cell.objects[0].token, "obj-1");
    assert_eq!(public_cell.objects[0].display_name, "Brass Astrolabe");
}

/// Regression #5 (P1): Player commands cannot supply DM override flags to
/// suppress opponent reactions or bypass spell rules.
#[test]
fn pr12_reg5_player_commands_cannot_override_reactions_or_spell_rules() {
    // Even if a client sends JSON containing legacy override keys, deserializing
    // MemoryAttackCommand / MemoryCastCommand ignores them and reactions still trigger.
    let raw_attack_json = r#"{
        "attacker": "Source",
        "target": "Hero",
        "attack": "claw",
        "no_reactions": true
    }"#;
    let parsed_attack: MemoryAttackCommand = serde_json::from_str(raw_attack_json).unwrap();
    let hit_state = load_hit_shield_state("2024");
    match execute_command(
        &hit_state,
        None,
        &MemoryCommand::Attack(parsed_attack),
        &ExecutionContext::with_seed_and_nonce(Some(3), 0x1234),
    ) {
        ExecutionOutcome::Pending { notice, .. } => {
            assert_eq!(notice.who, "Hero");
            assert_eq!(notice.reaction, "Shield");
        }
        other => panic!("attack must still open Shield reaction window, got {other:?}"),
    }

    let raw_cast_json = r#"{
        "who": "Source",
        "ability": "magic-missile",
        "targets": ["Hero"],
        "no_reactions": true,
        "ignore_components": true,
        "no_legendary_resist": true
    }"#;
    let parsed_cast: MemoryCastCommand = serde_json::from_str(raw_cast_json).unwrap();
    let mm_state = load_magic_missile_state("2024");
    match execute_command(
        &mm_state,
        None,
        &MemoryCommand::Cast(parsed_cast),
        &ExecutionContext::seeded(21),
    ) {
        ExecutionOutcome::Pending { notice, .. } => {
            assert_eq!(notice.who, "Hero");
            assert_eq!(notice.reaction, "Shield");
        }
        other => panic!("cast must still open Shield reaction window, got {other:?}"),
    }
}

/// Regression #6 (P2): AoE preview respects shape/facing and `available_actions`
/// accurately gates on turn ownership, pending reactions, action economy, and
/// incapacitation.
#[test]
fn pr12_reg6_aoe_shapes_and_available_actions_gating() {
    let controlled_hero: BTreeSet<String> = ["Hero".to_string()].into_iter().collect();
    let empty_mem = PlayerObservationMemory::default();
    let grid_open = load_paired_grid_state("A", true);

    let sphere_req = PreviewRequest {
        actor: None,
        move_budget_ft: None,
        path_to: None,
        aoe: Some(AoePreviewQuery {
            shape: AreaShape::Sphere,
            origin: Position::Cell { x: 2, y: 1 },
            radius_ft: 20,
            facing: None,
            width_ft: None,
        }),
    };
    let line_east_req = PreviewRequest {
        actor: None,
        move_budget_ft: None,
        path_to: None,
        aoe: Some(AoePreviewQuery {
            shape: AreaShape::Line,
            origin: Position::Cell { x: 2, y: 1 },
            radius_ft: 20,
            facing: Some(Facing::East),
            width_ft: Some(5),
        }),
    };
    let line_no_facing_req = PreviewRequest {
        actor: None,
        move_budget_ft: None,
        path_to: None,
        aoe: Some(AoePreviewQuery {
            shape: AreaShape::Line,
            origin: Position::Cell { x: 2, y: 1 },
            radius_ft: 20,
            facing: None,
            width_ft: Some(5),
        }),
    };

    let sphere_view = project_player_view(&PlayerViewInput {
        state: &grid_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: Some(&sphere_req),
        events: &[],
    });
    let line_view = project_player_view(&PlayerViewInput {
        state: &grid_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: Some(&line_east_req),
        events: &[],
    });
    let line_err_view = project_player_view(&PlayerViewInput {
        state: &grid_open,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: Some(&line_no_facing_req),
        events: &[],
    });

    let sphere_prev = sphere_view.previews.as_ref().unwrap();
    let line_prev = line_view.previews.as_ref().unwrap();
    let line_err_prev = line_err_view.previews.as_ref().unwrap();
    assert!(sphere_prev.aoe_error.is_none());
    assert!(line_prev.aoe_error.is_none());
    assert_ne!(
        sphere_prev.aoe_affected, line_prev.aoe_affected,
        "Sphere and Line AoEs must return distinct affected cells"
    );
    assert!(
        line_prev.aoe_affected.len() < sphere_prev.aoe_affected.len(),
        "5ft-wide East line should cover fewer cells than 20ft-radius sphere"
    );
    assert!(
        line_err_prev.aoe_error.is_some(),
        "Line without facing must return explicit aoe_error"
    );
    assert!(line_err_prev.aoe_affected.is_empty());

    // --- available_actions gating ---
    let mut mm_state = load_magic_missile_state("2024");
    // Turn 0 is Source's turn: Hero has no normal actions available.
    let off_turn = project_player_view(&PlayerViewInput {
        state: &mm_state,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(
        off_turn.available_actions.is_empty(),
        "Hero must have no available actions on Source's turn: {:?}",
        off_turn.available_actions
    );

    // Open Hero's Shield reaction window -> ONLY Shield reaction is available for Hero.
    let cast = MemoryCommand::Cast(default_cast("Source", "magic-missile", vec!["Hero"]));
    let cont = match execute_command(&mm_state, None, &cast, &ExecutionContext::seeded(21)) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected Pending, got {other:?}"),
    };
    let during_window = project_player_view(&PlayerViewInput {
        state: &mm_state,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: Some(&cont),
        preview: None,
        events: &[],
    });
    assert_eq!(during_window.available_actions.len(), 1);
    assert_eq!(during_window.available_actions[0].kind, "reaction");
    assert_eq!(during_window.available_actions[0].id, "Shield");

    // Settle Hero taking Shield -> Hero spent reaction; still Source's turn -> empty available_actions.
    let settled_state = match execute_command(
        &mm_state,
        Some(&cont),
        &MemoryCommand::RespondReaction {
            reaction_id: cont.window.id.clone(),
            actor: "Hero".into(),
            choice: ReactionAnswer::Take,
        },
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Settled { next_state, .. } => next_state,
        other => panic!("expected Settled, got {other:?}"),
    };
    let after_reaction = project_player_view(&PlayerViewInput {
        state: &settled_state,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(
        after_reaction.available_actions.is_empty(),
        "after spending reaction on Source's turn, Hero must have no available actions"
    );

    // Advance to Hero's turn (turn 1): sword attack available, reaction Shield NOT listed.
    mm_state.turn = 1;
    let hero_turn = project_player_view(&PlayerViewInput {
        state: &mm_state,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(hero_turn
        .available_actions
        .iter()
        .any(|a| a.id == "sword" && a.kind == "attack"));
    assert!(
        !hero_turn.available_actions.iter().any(|a| a.id == "shield"),
        "reaction ability must not appear as normal turn action"
    );

    // Spend Hero's action -> sword disappears.
    let hero_idx = mm_state.find_index("Hero").unwrap();
    mm_state.combatants[hero_idx].action_used = true;
    let hero_spent = project_player_view(&PlayerViewInput {
        state: &mm_state,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(hero_spent.available_actions.is_empty());

    // Reset action_used but apply incapacitated -> still empty.
    mm_state.combatants[hero_idx].action_used = false;
    mm_state.combatants[hero_idx]
        .conditions
        .push(ActiveCondition {
            condition: "incapacitated".into(),
            source: None,
            linked: None,
            duration: None,
            save_ends: None,
            ends_on: Vec::new(),
            created_by: None,
            cast_level: None,
            concentration: false,
            applied_round: 1,
            charges: None,
            notes: None,
        });
    let hero_incap = project_player_view(&PlayerViewInput {
        state: &mm_state,
        controlled_combatants: controlled_hero,
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert!(hero_incap.available_actions.is_empty());
}

/// Regression #7A (P2): Control switching between Hero, Ally, and both
/// strictly reflects only the active `controlled_combatants` set.
#[test]
fn pr12_reg7_control_switching_isolation() {
    let grid_closed = load_paired_grid_state("A", false);
    let empty_mem = PlayerObservationMemory::default();

    let hero_only = project_player_view(&PlayerViewInput {
        state: &grid_closed,
        controlled_combatants: ["Hero".to_string()].into_iter().collect(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    assert_eq!(hero_only.combatants.len(), 1);
    assert!(!serde_json::to_string(&hero_only)
        .unwrap()
        .contains("Crimson Lantern"));

    let ally_only = project_player_view(&PlayerViewInput {
        state: &grid_closed,
        controlled_combatants: ["Ally".to_string()].into_iter().collect(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let ally_json = serde_json::to_string(&ally_only).unwrap();
    assert!(ally_json.contains("Crimson Lantern"));
    assert!(ally_json.contains("一座沉默的石像"));
    assert!(!ally_json.contains("Brass Astrolabe"));
    assert!(!ally_json.contains("Gilded Gargoyle"));

    let both = project_player_view(&PlayerViewInput {
        state: &grid_closed,
        controlled_combatants: ["Hero".to_string(), "Ally".to_string()]
            .into_iter()
            .collect(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: None,
        events: &[],
    });
    let both_json = serde_json::to_string(&both).unwrap();
    assert!(both_json.contains("Brass Astrolabe"));
    assert!(both_json.contains("Crimson Lantern"));
    assert_eq!(both.combatants.len(), 3);
}

#[derive(Serialize, Deserialize)]
struct SubprocessResumePayload {
    state: EncounterState,
    continuation_json: String,
    choice: ReactionAnswer,
}

#[derive(Serialize, Deserialize)]
struct SubprocessResumeResult {
    hero_hp: i32,
    hero_slot: i32,
    dice_rolls: Vec<RecordedDieRoll>,
}

/// Worker invoked by `pr12_reg7_independent_subprocess_resume_and_zero_cwd_io`
/// in a separate OS process with an empty temporary current working directory.
#[test]
#[ignore]
fn a1b_subprocess_resume_worker() {
    use std::io::Read;
    let mut raw = String::new();
    std::io::stdin()
        .read_to_string(&mut raw)
        .expect("read stdin payload");
    let mut payload: SubprocessResumePayload =
        serde_json::from_str(&raw).expect("parse subprocess payload");
    payload.state.rebuild_caches();
    let cont = PendingContinuationState::from_json(&payload.continuation_json)
        .expect("parse continuation in worker");
    let respond = MemoryCommand::RespondReaction {
        reaction_id: cont.window.id.clone(),
        actor: cont.window.who.clone(),
        choice: payload.choice,
    };
    match execute_command(
        &payload.state,
        Some(&cont),
        &respond,
        &ExecutionContext::random(),
    ) {
        ExecutionOutcome::Settled {
            next_state,
            dice_rolls,
            ..
        } => {
            let result = SubprocessResumeResult {
                hero_hp: hp(&next_state, "Hero"),
                hero_slot: slot(&next_state, "Hero"),
                dice_rolls,
            };
            println!(
                "__WEBDND_SUBPROC_RESULT__:{}",
                serde_json::to_string(&result).unwrap()
            );
        }
        other => panic!("worker expected Settled, got {other:?}"),
    }
}

/// Regression #7B (P2): Resumes a serialized hit-reaction continuation inside
/// an independent OS subprocess whose CWD is an empty directory, proving both
/// real cross-process continuation and zero CWD file I/O during execution.
#[test]
fn pr12_reg7_independent_subprocess_resume_and_zero_cwd_io() {
    let state = load_hit_shield_state("2024");
    let hit_seed = 3u64;
    let attack = MemoryCommand::Attack(default_attack("Source", "Hero", Some("claw")));

    // Parent process pauses on Shield reaction window.
    let cont = match execute_command(
        &state,
        None,
        &attack,
        &ExecutionContext::with_seed_and_nonce(Some(hit_seed), 0x1234),
    ) {
        ExecutionOutcome::Pending { continuation, .. } => continuation,
        other => panic!("expected Pending, got {other:?}"),
    };
    let cont_json = cont.to_json().expect("serialize continuation");

    // In-process reference run for comparison.
    let ref_pass = MemoryCommand::RespondReaction {
        reaction_id: cont.window.id.clone(),
        actor: "Hero".into(),
        choice: ReactionAnswer::Pass,
    };
    let (ref_hp, ref_slot, ref_rolls) =
        match execute_command(&state, Some(&cont), &ref_pass, &ExecutionContext::random()) {
            ExecutionOutcome::Settled {
                next_state,
                dice_rolls,
                ..
            } => (
                hp(&next_state, "Hero"),
                slot(&next_state, "Hero"),
                dice_rolls,
            ),
            other => panic!("expected Settled, got {other:?}"),
        };

    // Spawn independent child process in an empty directory (no rules/, no saves/).
    let empty_cwd =
        std::env::temp_dir().join(format!("webdnd-phase1b-subproc-cwd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&empty_cwd);
    std::fs::create_dir_all(&empty_cwd).expect("create empty cwd");

    let payload = SubprocessResumePayload {
        state: state.clone(),
        continuation_json: cont_json,
        choice: ReactionAnswer::Pass,
    };
    let payload_json = serde_json::to_string(&payload).expect("serialize payload");

    let mut child = Command::new(std::env::current_exe().expect("current test exe"))
        .args([
            "--exact",
            "a1b_subprocess_resume_worker",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(&empty_cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn subprocess worker");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(payload_json.as_bytes())
        .expect("write payload to worker stdin");
    let output = child.wait_with_output().expect("wait for worker");
    assert!(
        output.status.success(),
        "subprocess worker failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // Verify zero files were created in the empty working directory.
    let entries: Vec<_> = std::fs::read_dir(&empty_cwd)
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let _ = std::fs::remove_dir_all(&empty_cwd);
    assert!(
        entries.is_empty(),
        "worker must not create any files in cwd, found: {entries:?}"
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let result_line = stdout
        .lines()
        .find_map(|line| line.strip_prefix("__WEBDND_SUBPROC_RESULT__:"))
        .unwrap_or_else(|| panic!("missing worker result marker in stdout:\n{stdout}"));
    let sub_result: SubprocessResumeResult =
        serde_json::from_str(result_line).expect("parse worker result");

    assert_eq!(sub_result.hero_hp, ref_hp);
    assert_eq!(sub_result.hero_slot, ref_slot);
    assert_eq!(sub_result.dice_rolls, ref_rolls);
}
