//! Phase 1B integration tests covering A1B-1 through A1B-6.
//!
//! Purely synthetic content and zero persistent save directories.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use combat_sim::content::{ContentRegistry, ContentSources};
use combat_sim::dice::{seeded_rng, DiceRng};
use combat_sim::memory::{
    execute_command, ExecutionContext, ExecutionOutcome, MemoryAttackCommand, MemoryCastCommand,
    MemoryCommand, PendingContinuationState, ReactionAnswer, RejectionReason,
    CONTINUATION_SCHEMA_VERSION,
};
use combat_sim::projection::{
    project_player_view, AoePreviewQuery, KnowledgeState, PlayerObservationMemory, PlayerViewInput,
    PreviewRequest, ProjectionMode,
};
use combat_sim::space::{AreaShape, Position};
use combat_sim::state::{EncounterState, NewEncounter};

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

fn load_paired_grid_state(variant: &str, open_door: bool) -> EncounterState {
    let dir = temp_dir(&format!("grid-{variant}-{open_door}"));
    let manifest = dir.join("manifest.yaml");
    std::fs::write(
        &manifest,
        "name: Paired Grid\nruleset: \"2024\"\nlibrary: [library]\n",
    )
    .unwrap();
    let (enemy_id, enemy_name, appearance, obj_id, obj_name, secret_light, enemy_pos, enemy_hp) =
        if variant == "A" {
            (
                "warden_a",
                "Gilded Gargoyle",
                "一座沉默的石像",
                "relic-a",
                "Crimson Lantern",
                "bright",
                "[5, 1]",
                45,
            )
        } else {
            (
                "warden_b",
                "Shadow Wraith",
                "一团幽暗的雾影",
                "relic-b",
                "Obsidian Mirror",
                "dim",
                "[5, 2]",
                82,
            )
        };
    let door_wall = if open_door { "false" } else { "true" };
    let door_cover = if open_door { "none" } else { "total" };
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
  - id: paired-grid
    name: "Observatory Corridor"
    mode: grid
    light: bright
    grid:
      cell: 5
      legend:
        ".": {{ wall: false, zone: public-hall }}
        "W": {{ wall: true }}
        "D": {{ wall: {door_wall}, cover: {door_cover}, zone: door-cell }}
        "s": {{ wall: false, zone: secret-room }}
      rows:
        - "WWWWWWW"
        - "W..DssW"
        - "W..WssW"
        - "WWWWWWW"
    objects:
      - {{ id: public-console, zone: public-hall, name: "Brass Astrolabe" }}
      - {{ id: {obj_id}, zone: secret-room, name: "{obj_name}", description: "secret-{secret_light}" }}
encounters:
  - id: paired
    scene: paired-grid
    members:
      - {{ creature: {enemy_id}, pos: {enemy_pos} }}
"#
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
    // uncontrolled PCs' vision is NEVER merged!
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
    let cast = MemoryCommand::Cast(MemoryCastCommand {
        who: "Source".into(),
        ability: "magic-missile".into(),
        targets: vec!["Hero".into()],
        option: None,
        slot: None,
        material: None,
        ignore_components: false,
        confirm_manual: None,
        adv: false,
        dis: false,
        no_reactions: false,
        nonlethal: false,
        exempt: vec![],
        unanchored: false,
        ring: false,
        side: None,
        facing: None,
        no_legendary_resist: false,
        use_legendary_resist: false,
        sustain: false,
        amount: None,
        metamagic: None,
        scroll: false,
    });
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
    let invalid = MemoryCommand::Attack(MemoryAttackCommand {
        attacker: "Source".into(),
        target: "Hero".into(),
        attack: None,
        adv: false,
        dis: false,
        multi: false,
        no_reactions: false,
        nonlethal: false,
        unarmed: false,
        offhand: false,
        adjacent: false,
        one: false,
        use_bi: false,
        use_inspiration: false,
    });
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
        let cast = MemoryCommand::Cast(MemoryCastCommand {
            who: "Source".into(),
            ability: "magic-missile".into(),
            targets: vec!["Hero".into()],
            option: None,
            slot: None,
            material: None,
            ignore_components: false,
            confirm_manual: None,
            adv: false,
            dis: false,
            no_reactions: false,
            nonlethal: false,
            exempt: vec![],
            unanchored: false,
            ring: false,
            side: None,
            facing: None,
            no_legendary_resist: false,
            use_legendary_resist: false,
            sustain: false,
            amount: None,
            metamagic: None,
            scroll: false,
        });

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
        let attack = MemoryCommand::Attack(MemoryAttackCommand {
            attacker: "Source".into(),
            target: "Hero".into(),
            attack: Some("claw".into()),
            adv: false,
            dis: false,
            multi: false,
            no_reactions: false,
            nonlethal: false,
            unarmed: false,
            offhand: false,
            adjacent: false,
            one: false,
            use_bi: false,
            use_inspiration: false,
        });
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
        assert_eq!(restored, cont);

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
    let cast = MemoryCommand::Cast(MemoryCastCommand {
        who: "Source".into(),
        ability: "magic-missile".into(),
        targets: vec!["Hero".into(), "Hero".into(), "Bystander".into()],
        option: None,
        slot: None,
        material: None,
        ignore_components: false,
        confirm_manual: None,
        adv: false,
        dis: false,
        no_reactions: false,
        nonlethal: false,
        exempt: vec![],
        unanchored: false,
        ring: false,
        side: None,
        facing: None,
        no_legendary_resist: false,
        use_legendary_resist: false,
        sustain: false,
        amount: None,
        metamagic: None,
        scroll: false,
    });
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
    let attack = MemoryCommand::Attack(MemoryAttackCommand {
        attacker: "Source".into(),
        target: "Hero".into(),
        attack: Some("claw".into()),
        adv: false,
        dis: false,
        multi: false,
        no_reactions: false,
        nonlethal: false,
        unarmed: false,
        offhand: false,
        adjacent: false,
        one: false,
        use_bi: false,
        use_inspiration: false,
    });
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
    let mut bad_dice = cont.clone();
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
    let mut bad_sides = cont.clone();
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
    let mut bad_ctx = cont.clone();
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
    let mut bad_schema = cont.clone();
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
    let oot = MemoryCommand::Attack(MemoryAttackCommand {
        attacker: "Hero".into(),
        target: "Source".into(),
        attack: None,
        adv: false,
        dis: false,
        multi: false,
        no_reactions: false,
        nonlethal: false,
        unarmed: true,
        offhand: false,
        adjacent: false,
        one: false,
        use_bi: false,
        use_inspiration: false,
    });
    match execute_command(&state, None, &oot, &ExecutionContext::seeded(1)) {
        ExecutionOutcome::Rejected { reason } => assert_eq!(reason, RejectionReason::NotYourTurn),
        other => panic!("expected NotYourTurn, got {other:?}"),
    }

    // Unknown combatant
    let unknown = MemoryCommand::Attack(MemoryAttackCommand {
        attacker: "Source".into(),
        target: "Ghost".into(),
        attack: Some("claw".into()),
        adv: false,
        dis: false,
        multi: false,
        no_reactions: false,
        nonlethal: false,
        unarmed: false,
        offhand: false,
        adjacent: false,
        one: false,
        use_bi: false,
        use_inspiration: false,
    });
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

    // --- Grid double-blind test before opening door ---
    let grid_a = load_paired_grid_state("A", false);
    let grid_b = load_paired_grid_state("B", false);

    let view_a = project_player_view(&PlayerViewInput {
        state: &grid_a,
        controlled_combatants: controlled_hero.clone(),
        identified_ids: BTreeSet::new(),
        appearances: BTreeMap::new(),
        known_facts: BTreeSet::new(),
        last_observed: &empty_mem,
        pending: None,
        preview: Some(&PreviewRequest {
            actor: Some("Hero".into()),
            move_budget_ft: Some(30),
            path_to: Some(Position::Cell { x: 5, y: 1 }),
            aoe: Some(AoePreviewQuery {
                shape: AreaShape::Sphere,
                origin: Position::Cell { x: 2, y: 1 },
                radius_ft: 20,
            }),
        }),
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
        preview: Some(&PreviewRequest {
            actor: Some("Hero".into()),
            move_budget_ft: Some(30),
            path_to: Some(Position::Cell { x: 5, y: 1 }),
            aoe: Some(AoePreviewQuery {
                shape: AreaShape::Sphere,
                origin: Position::Cell { x: 2, y: 1 },
                radius_ft: 20,
            }),
        }),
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
    assert!(
        view_a
            .cells
            .iter()
            .find(|c| c.x == 5 && c.y == 1)
            .unwrap()
            .knowledge
            == KnowledgeState::Unexplored
    );
    let raw_json_a = serde_json::to_string(&view_a).unwrap();
    assert!(!raw_json_a.contains("Gilded Gargoyle"));
    assert!(!raw_json_a.contains("Crimson Lantern"));
    assert!(!raw_json_a.contains("relic-a"));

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
    scene_mut.objects.retain(|o| o.id != "relic-a");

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
