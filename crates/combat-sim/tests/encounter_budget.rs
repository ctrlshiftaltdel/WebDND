//! Integration tests for Encounter Budget & Difficulty Assessment
//! (`combat-sim budget`, `rules.encounter_budget`, DEC-C5 / DEC-C6).
//!
//! Default tracked `rules/combat/{2014,2024}/rules.yaml` ship strictly SRD 5.1 /
//! SRD 5.2.1 content and do not embed DMG encounter budget tables. These tests
//! verify both that default libraries fail closed when `encounter_budget` is
//! absent and that the generic `combat_sim::budget` engine works across both
//! `thresholds` and `budgets` modes using genuinely original synthetic test
//! fixtures (distinct synthetic CR->XP curve, multiplier ladder, brackets, and
//! party-size thresholds).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use combat_sim::budget::{
    evaluate_budget, format_budget_report, parse_cr_specs, parse_monster_specs, parse_party_levels,
    BudgetReport, BudgetRequest, CrSpec, MonsterSpec, PartySizeShift, XpSource,
};
use combat_sim::content::schema::{
    Creature, EncounterBudgetMode, EncounterBudgetRules, EncounterBudgetTier,
    EncounterMultiplierBracket, EncounterMultiplierRules,
};
use combat_sim::content::{self, ContentRegistry, ContentSources};

fn combat_lib_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/combat")
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_edition(edition: &str) -> ContentRegistry {
    let sources = ContentSources {
        libraries: vec![combat_lib_root()],
        ..ContentSources::default()
    };
    sources
        .load_with_ruleset(Some(edition))
        .unwrap_or_else(|err| panic!("load {edition} ruleset: {err:#}"))
}

/// Original synthetic CR->XP lookup (linear 100*CR for integer CR 1..=30,
/// plus simple fractional values 5/15/30/60).
fn synthetic_cr_xp() -> BTreeMap<String, u32> {
    let mut map = BTreeMap::from([
        ("0".into(), 5),
        ("1/8".into(), 15),
        ("1/4".into(), 30),
        ("1/2".into(), 60),
    ]);
    for cr in 1u32..=30 {
        map.insert(cr.to_string(), cr * 100);
    }
    map
}

/// Original synthetic thresholds table:
/// - Linear per-character XP: 100/200/300/400 * level
/// - Original 6-step multiplier ladder: [0.75, 1.0, 1.25, 1.75, 2.25, 3.0]
/// - Original 5 monster-count brackets: 1, 2-3, 4-7, 8-12, 13+
/// - Original party-size shift thresholds: small <= 3, large >= 7
fn synthetic_thresholds_rules() -> EncounterBudgetRules {
    let mut per_character_xp = BTreeMap::new();
    for lvl in 1u32..=20 {
        let base = lvl * 100;
        per_character_xp.insert(
            lvl,
            BTreeMap::from([
                ("easy".into(), base),
                ("medium".into(), base * 2),
                ("hard".into(), base * 3),
                ("deadly".into(), base * 4),
            ]),
        );
    }
    EncounterBudgetRules {
        edition: Some("2014".into()),
        mode: EncounterBudgetMode::Thresholds,
        tiers: vec![
            EncounterBudgetTier {
                id: "easy".into(),
                label: "Easy".into(),
            },
            EncounterBudgetTier {
                id: "medium".into(),
                label: "Medium".into(),
            },
            EncounterBudgetTier {
                id: "hard".into(),
                label: "Hard".into(),
            },
            EncounterBudgetTier {
                id: "deadly".into(),
                label: "Deadly".into(),
            },
        ],
        below_first_label: "Trivial".into(),
        above_last_label: None,
        per_character_xp,
        multipliers: Some(EncounterMultiplierRules {
            steps: vec![0.75, 1.0, 1.25, 1.75, 2.25, 3.0],
            brackets: vec![
                EncounterMultiplierBracket {
                    min_monsters: 1,
                    max_monsters: Some(1),
                    step: 1,
                },
                EncounterMultiplierBracket {
                    min_monsters: 2,
                    max_monsters: Some(3),
                    step: 2,
                },
                EncounterMultiplierBracket {
                    min_monsters: 4,
                    max_monsters: Some(7),
                    step: 3,
                },
                EncounterMultiplierBracket {
                    min_monsters: 8,
                    max_monsters: Some(12),
                    step: 4,
                },
                EncounterMultiplierBracket {
                    min_monsters: 13,
                    max_monsters: None,
                    step: 5,
                },
            ],
            small_party_max: Some(3),
            large_party_min: Some(7),
        }),
        cr_xp: synthetic_cr_xp(),
    }
}

/// Original synthetic budgets table (no multipliers; linear per-level progression: 100/150/220 * level).
fn synthetic_budgets_rules() -> EncounterBudgetRules {
    let mut per_character_xp = BTreeMap::new();
    for lvl in 1u32..=20 {
        let base = lvl;
        per_character_xp.insert(
            lvl,
            BTreeMap::from([
                ("low".into(), base * 100),
                ("moderate".into(), base * 150),
                ("high".into(), base * 220),
            ]),
        );
    }
    EncounterBudgetRules {
        edition: Some("2024".into()),
        mode: EncounterBudgetMode::Budgets,
        tiers: vec![
            EncounterBudgetTier {
                id: "low".into(),
                label: "Low".into(),
            },
            EncounterBudgetTier {
                id: "moderate".into(),
                label: "Moderate".into(),
            },
            EncounterBudgetTier {
                id: "high".into(),
                label: "High".into(),
            },
        ],
        below_first_label: "Below Low".into(),
        above_last_label: Some("Above High".into()),
        per_character_xp,
        multipliers: None,
        cr_xp: synthetic_cr_xp(),
    }
}

fn load_edition_with_synthetic_budget(edition: &str) -> ContentRegistry {
    let mut reg = load_edition(edition);
    reg.rules.encounter_budget = Some(match edition {
        "2014" => synthetic_thresholds_rules(),
        "2024" => synthetic_budgets_rules(),
        other => panic!("unexpected edition {other}"),
    });
    reg
}

fn write_synthetic_overlay(dir: &Path, rules: &EncounterBudgetRules) -> PathBuf {
    fs::create_dir_all(dir).expect("create synthetic overlay dir");
    let yaml = serde_norway::to_string(&serde_json::json!({
        "rules": {
            "encounter_budget": rules
        }
    }))
    .expect("serialize synthetic budget overlay");
    fs::write(dir.join("rules.yaml"), yaml).expect("write synthetic rules.yaml");
    dir.to_path_buf()
}

fn run_cli(args: &[&str], cwd: Option<&Path>) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_combat-sim"));
    cmd.env_remove("COMBAT_SIM_CAMPAIGN");
    cmd.env_remove("TALKDND_ROOT");
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.args(args)
        .output()
        .expect("failed to execute combat-sim")
}

#[test]
fn default_srd_libraries_do_not_ship_non_srd_encounter_budget_tables() {
    for edition in ["2014", "2024"] {
        let reg = load_edition(edition);
        assert!(
            reg.rules.encounter_budget.is_none(),
            "default SRD {edition} rules.yaml must not embed non-SRD encounter_budget tables"
        );
        let err = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![5, 5, 5, 5],
                monsters: vec![],
                crs: vec![CrSpec {
                    cr: "5".into(),
                    count: 1,
                }],
            },
        )
        .expect_err("default SRD library without encounter_budget must fail closed");
        assert!(
            format!("{err:#}").contains("encounter budget rules are not configured"),
            "{edition}: unexpected error {err:#}"
        );
    }
}

#[test]
fn thresholds_mode_multiplier_brackets_party_size_shifts_and_ratings() {
    let reg = load_edition_with_synthetic_budget("2014");
    let rules = reg
        .rules
        .encounter_budget
        .as_ref()
        .expect("synthetic rules");
    assert_eq!(rules.mode, EncounterBudgetMode::Thresholds);
    assert_eq!(rules.edition.as_deref(), Some("2014"));
    assert_eq!(rules.per_character_xp.len(), 20);
    assert_eq!(rules.cr_xp.len(), 34);

    // Normal party (4 PCs): verify all 5 synthetic monster-count brackets.
    for (count, expected_mult) in [
        (1u32, 1.0),
        (2, 1.25),
        (3, 1.25),
        (4, 1.75),
        (7, 1.75),
        (8, 2.25),
        (12, 2.25),
        (13, 3.0),
        (18, 3.0),
    ] {
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![5, 5, 5, 5],
                monsters: vec![],
                crs: vec![CrSpec {
                    cr: "1".into(),
                    count,
                }],
            },
        )
        .expect("evaluate normal party");
        let mult = report
            .multiplier
            .as_ref()
            .expect("thresholds uses multiplier");
        assert_eq!(mult.base, expected_mult, "base mult for count {count}");
        assert_eq!(
            mult.effective, expected_mult,
            "effective mult for count {count}"
        );
        assert_eq!(mult.party_size_shift, PartySizeShift::None);
        assert!(!mult.capped);
        assert_eq!(report.raw_xp, u64::from(count) * 100);
        assert_eq!(
            report.adjusted_xp,
            ((report.raw_xp as f64) * expected_mult).round() as u64
        );
    }

    // Small party (<= 3 PCs): shifts up one step, capped at 3.0.
    for (count, expected_base, expected_eff, expected_capped) in [
        (1u32, 1.0, 1.25, false),
        (2, 1.25, 1.75, false),
        (4, 1.75, 2.25, false),
        (8, 2.25, 3.0, false),
        (13, 3.0, 3.0, true),
    ] {
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![5, 5, 5],
                monsters: vec![],
                crs: vec![CrSpec {
                    cr: "1".into(),
                    count,
                }],
            },
        )
        .expect("evaluate small party");
        let mult = report.multiplier.as_ref().expect("multiplier");
        assert_eq!(mult.base, expected_base, "small party base count {count}");
        assert_eq!(
            mult.effective, expected_eff,
            "small party eff count {count}"
        );
        assert_eq!(mult.party_size_shift, PartySizeShift::SmallPartyUp);
        assert_eq!(mult.capped, expected_capped);
    }

    // Large party (>= 7 PCs): shifts down one step, floored at 0.75 for 1 monster.
    for (count, expected_base, expected_eff) in [
        (1u32, 1.0, 0.75),
        (2, 1.25, 1.0),
        (4, 1.75, 1.25),
        (8, 2.25, 1.75),
        (13, 3.0, 2.25),
    ] {
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![5, 5, 5, 5, 5, 5, 5],
                monsters: vec![],
                crs: vec![CrSpec {
                    cr: "1".into(),
                    count,
                }],
            },
        )
        .expect("evaluate large party");
        let mult = report.multiplier.as_ref().expect("multiplier");
        assert_eq!(mult.base, expected_base, "large party base count {count}");
        assert_eq!(
            mult.effective, expected_eff,
            "large party eff count {count}"
        );
        assert_eq!(mult.party_size_shift, PartySizeShift::LargePartyDown);
        assert!(!mult.capped);
    }

    // All 5 difficulty ratings for a 4x L1 synthetic party (Easy=400, Med=800, Hard=1200, Deadly=1600).
    for (cr, count, expected_adjusted, expected_diff) in [
        ("2", 1, 200u64, "Trivial"), // 200 * 1.0 = 200 < 400
        ("2", 2, 500, "Easy"),       // 400 * 1.25 = 500 >= 400, < 800
        ("8", 1, 800, "Medium"),     // 800 * 1.0 = 800 >= 800, < 1200
        ("2", 4, 1400, "Hard"),      // 800 * 1.75 = 1400 >= 1200, < 1600
        ("4", 3, 1500, "Hard"),      // 1200 * 1.25 = 1500 >= 1200, < 1600
        ("16", 1, 1600, "Deadly"),   // 1600 * 1.0 = 1600 >= 1600
    ] {
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![1, 1, 1, 1],
                monsters: vec![],
                crs: vec![CrSpec {
                    cr: cr.into(),
                    count,
                }],
            },
        )
        .expect("evaluate difficulty");
        assert_eq!(
            report.adjusted_xp, expected_adjusted,
            "CR {cr} x{count} adjusted_xp"
        );
        assert_eq!(
            report.difficulty, expected_diff,
            "CR {cr} x{count} (adjusted={})",
            report.adjusted_xp
        );
    }

    // Mixed-level party sum check (4 PCs, levels 1+4+5+6=16 -> 1600/3200/4800/6400).
    let mixed = evaluate_budget(
        &reg,
        &BudgetRequest {
            party_levels: vec![1, 4, 5, 6],
            monsters: vec![],
            crs: vec![CrSpec {
                cr: "20".into(),
                count: 2,
            }],
        },
    )
    .expect("mixed party");
    let tier_map: BTreeMap<&str, u64> = mixed.tiers.iter().map(|t| (t.id.as_str(), t.xp)).collect();
    assert_eq!(tier_map["easy"], 1600);
    assert_eq!(tier_map["medium"], 3200);
    assert_eq!(tier_map["hard"], 4800);
    assert_eq!(tier_map["deadly"], 6400);
    assert_eq!(mixed.adjusted_xp, 5000); // 4000 * 1.25
    assert_eq!(mixed.difficulty, "Hard"); // 5000 >= 4800, < 6400
}

#[test]
fn budgets_mode_direct_sum_no_multiplier_and_headroom() {
    let reg = load_edition_with_synthetic_budget("2024");
    let rules = reg
        .rules
        .encounter_budget
        .as_ref()
        .expect("synthetic rules");
    assert_eq!(rules.mode, EncounterBudgetMode::Budgets);
    assert_eq!(rules.edition.as_deref(), Some("2024"));
    assert!(
        rules.multipliers.is_none(),
        "budgets mode has no multipliers"
    );
    assert_eq!(rules.per_character_xp.len(), 20);
    assert_eq!(rules.cr_xp.len(), 34);

    // 4x L5 synthetic party: Low=2000, Moderate=3000, High=4400.
    // Even with 15 monsters or party of 2/7, multiplier stays None and adjusted_xp == raw_xp.
    for (party, count, expected_raw) in [
        (vec![5, 5], 15u32, 900u64),
        (vec![5, 5, 5, 5], 15, 900),
        (vec![5, 5, 5, 5, 5, 5, 5], 15, 900),
    ] {
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: party,
                monsters: vec![],
                crs: vec![CrSpec {
                    cr: "1/2".into(),
                    count,
                }],
            },
        )
        .expect("budgets direct sum");
        assert!(report.multiplier.is_none());
        assert_eq!(report.raw_xp, expected_raw);
        assert_eq!(report.adjusted_xp, expected_raw);
    }

    // All 5 difficulty ratings & remaining budget headroom for 4x L5 (2000 / 3000 / 4400).
    for (crs, expected_xp, expected_diff, expected_remaining) in [
        (
            vec![CrSpec {
                cr: "18".into(),
                count: 1,
            }],
            1800u64,
            "Below Low",
            200i64,
        ),
        (
            vec![CrSpec {
                cr: "2".into(),
                count: 10,
            }],
            2000,
            "Low",
            0,
        ),
        (
            vec![CrSpec {
                cr: "23".into(),
                count: 1,
            }],
            2300,
            "Moderate",
            700,
        ),
        (
            vec![
                CrSpec {
                    cr: "10".into(),
                    count: 2,
                },
                CrSpec {
                    cr: "12".into(),
                    count: 1,
                },
            ],
            3200,
            "High",
            1200,
        ),
        (
            vec![
                CrSpec {
                    cr: "20".into(),
                    count: 2,
                },
                CrSpec {
                    cr: "19".into(),
                    count: 1,
                },
            ],
            5900,
            "Above High",
            -1500,
        ),
    ] {
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![5, 5, 5, 5],
                monsters: vec![],
                crs,
            },
        )
        .expect("budgets rating check");
        assert_eq!(report.raw_xp, expected_xp);
        assert_eq!(report.difficulty, expected_diff);
        assert_eq!(report.remaining_budget, Some(expected_remaining));
    }

    // Verify rendered text includes headroom details with real SRD monsters
    // (SRD troll = 1800 XP, SRD mage = 2300 XP -> 5900 XP total).
    let over = evaluate_budget(
        &reg,
        &BudgetRequest {
            party_levels: vec![5, 5, 5, 5],
            monsters: vec![
                MonsterSpec {
                    id: "troll".into(),
                    count: 2,
                },
                MonsterSpec {
                    id: "mage".into(),
                    count: 1,
                },
            ],
            crs: vec![],
        },
    )
    .expect("troll+mage budget");
    let text = format_budget_report(&over);
    assert!(text.contains("no monster-count multiplier"), "{text}");
    assert!(text.contains("Difficulty: Above High"), "{text}");
    assert!(text.contains("exceeds High budget by 1500 XP"), "{text}");
}

#[test]
fn handcrafted_srd_pack_and_cr_fallback_resolution() {
    for edition in ["2014", "2024"] {
        let reg = load_edition_with_synthetic_budget(edition);

        // Handcrafted high-CR bosses + SRD pack creatures resolve from SRD creature XP,
        // while explicit `--cr` uses the synthetic `cr_xp` table.
        let report = evaluate_budget(
            &reg,
            &BudgetRequest {
                party_levels: vec![17, 17, 17, 17],
                monsters: vec![
                    MonsterSpec {
                        id: "adult-red-dragon".into(),
                        count: 1,
                    },
                    MonsterSpec {
                        id: "skeleton".into(),
                        count: 2,
                    },
                ],
                crs: vec![CrSpec {
                    cr: "1/4".into(),
                    count: 1,
                }],
            },
        )
        .unwrap_or_else(|err| panic!("{edition} resolution failed: {err:#}"));

        assert_eq!(report.monsters.len(), 3);
        assert_eq!(report.monsters[0].unit_xp, 18000);
        assert_eq!(report.monsters[0].xp_source, XpSource::CreatureXp);
        assert_eq!(report.monsters[1].unit_xp, 50);
        assert_eq!(report.monsters[2].unit_xp, 30);
        assert_eq!(report.monsters[2].xp_source, XpSource::ExplicitCrTable);
        assert_eq!(report.total_monsters, 4);
        assert_eq!(report.raw_xp, 18130);
    }

    // Creature with only `cr` (and `xp: None`) falls back to rules.encounter_budget.cr_xp (DEC-C6).
    let mut reg = load_edition_with_synthetic_budget("2024");
    let cr_only: Creature = serde_json::from_value(serde_json::json!({
        "id": "cr-only-beast",
        "name": "CR-Only Beast",
        "cr": "5"
    }))
    .expect("parse cr-only creature");
    reg.creatures.insert(
        "cr-only-beast".into(),
        cr_only,
        content::ContentSource::new("synthetic.yaml", None),
    );
    let report = evaluate_budget(
        &reg,
        &BudgetRequest {
            party_levels: vec![5, 5, 5, 5],
            monsters: vec![MonsterSpec {
                id: "cr-only-beast".into(),
                count: 2,
            }],
            crs: vec![],
        },
    )
    .expect("cr-only fallback should succeed");
    assert_eq!(report.monsters[0].unit_xp, 500);
    assert_eq!(report.monsters[0].xp_source, XpSource::CreatureCrTable);
    assert_eq!(report.raw_xp, 1000);

    // Creature with neither `xp` nor `cr` errors clearly.
    let no_meta: Creature = serde_json::from_value(serde_json::json!({
        "id": "no-cr-or-xp",
        "name": "Mystery"
    }))
    .expect("parse creature without cr or xp");
    reg.creatures.insert(
        "no-cr-or-xp".into(),
        no_meta,
        content::ContentSource::new("synthetic.yaml", None),
    );
    let err = evaluate_budget(
        &reg,
        &BudgetRequest {
            party_levels: vec![5, 5, 5, 5],
            monsters: vec![MonsterSpec {
                id: "no-cr-or-xp".into(),
                count: 1,
            }],
            crs: vec![],
        },
    )
    .expect_err("creature without cr or xp must error");
    assert!(
        err.to_string().contains("neither `xp` nor `cr`"),
        "unexpected error: {err:#}"
    );
}

#[test]
fn missing_encounter_budget_errors_without_fallback_and_check_validates_bad_tables() {
    // DEC-C5: missing encounter_budget must error rather than falling back to another edition.
    let mut reg = load_edition("2024");
    reg.rules.encounter_budget = None;
    let err = evaluate_budget(
        &reg,
        &BudgetRequest {
            party_levels: vec![5, 5, 5, 5],
            monsters: vec![],
            crs: vec![CrSpec {
                cr: "5".into(),
                count: 1,
            }],
        },
    )
    .expect_err("missing encounter_budget must fail");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("encounter budget rules are not configured") && msg.contains("no fallback"),
        "unexpected error: {msg}"
    );

    // content::check validates invalid encounter_budget tables cleanly.
    let mut bad = load_edition("2014");
    bad.rules.encounter_budget = Some(EncounterBudgetRules {
        edition: Some("custom".into()),
        mode: EncounterBudgetMode::Budgets,
        tiers: vec![
            EncounterBudgetTier {
                id: "low".into(),
                label: "Low".into(),
            },
            EncounterBudgetTier {
                id: "high".into(),
                label: "High".into(),
            },
        ],
        below_first_label: "".into(),
        above_last_label: None,
        per_character_xp: BTreeMap::from([(
            1,
            BTreeMap::from([("low".into(), 200), ("high".into(), 100)]),
        )]),
        multipliers: Some(EncounterMultiplierRules {
            steps: vec![1.0, 0.5],
            brackets: vec![EncounterMultiplierBracket {
                min_monsters: 2,
                max_monsters: Some(4),
                step: 5,
            }],
            small_party_max: Some(6),
            large_party_min: Some(4),
        }),
        cr_xp: BTreeMap::from([("1/3".into(), 50)]),
    });
    let report = content::check(&bad);
    let errors: Vec<String> = report.errors().map(|e| e.message.clone()).collect();
    assert!(
        errors.iter().any(|m| m.contains("below_first_label")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|m| m.contains("above_last_label")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|m| m.contains("missing level 2")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|m| m.contains("must not be less than previous tier")),
        "{errors:?}"
    );
    assert!(
        errors
            .iter()
            .any(|m| m.contains("strictly greater than previous step")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|m| m.contains("out of bounds")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|m| m.contains("small_party_max")),
        "{errors:?}"
    );
    assert!(
        errors.iter().any(|m| m.contains("invalid CR key `1/3`")),
        "{errors:?}"
    );
}

#[test]
fn cli_budget_text_json_combined_readonly_and_errors_with_synthetic_overlay() {
    let lib = combat_lib_root();
    let lib_str = lib.to_string_lossy().into_owned();
    let tmp_root = std::env::temp_dir().join(format!(
        "combat-sim-budget-synth-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&tmp_root);
    let overlay_14 = write_synthetic_overlay(&tmp_root.join("ov14"), &synthetic_thresholds_rules());
    let overlay_24 = write_synthetic_overlay(&tmp_root.join("ov24"), &synthetic_budgets_rules());
    let ov14_str = overlay_14.to_string_lossy().into_owned();
    let ov24_str = overlay_24.to_string_lossy().into_owned();

    // 1. Thresholds text output with --monsters (3 monsters -> synthetic x1.25)
    let out_2014 = run_cli(
        &[
            "--rules",
            "2014",
            "--lib",
            &lib_str,
            "--lib",
            &ov14_str,
            "budget",
            "--party",
            "5,5,5,5",
            "--monsters",
            "troll:2,mage:1",
        ],
        None,
    );
    assert!(
        out_2014.status.success(),
        "2014 budget failed: {}",
        String::from_utf8_lossy(&out_2014.stderr)
    );
    let text_2014 = String::from_utf8_lossy(&out_2014.stdout);
    assert!(
        text_2014.contains("Encounter Budget (2014 thresholds)"),
        "{text_2014}"
    );
    assert!(
        text_2014.contains("Thresholds: Easy 2000 | Medium 4000 | Hard 6000 | Deadly 8000 XP"),
        "{text_2014}"
    );
    assert!(text_2014.contains("Raw XP: 5900 XP"), "{text_2014}");
    assert!(
        text_2014.contains("Multiplier: x1.25 (base x1.25, 3 monster(s))"),
        "{text_2014}"
    );
    assert!(text_2014.contains("Adjusted XP: 7375 XP"), "{text_2014}");
    assert!(text_2014.contains("Difficulty: Hard"), "{text_2014}");

    // Cross-check the same 2014 command in JSON mode so text and JSON agree on x1.25.
    let out_2014_json = run_cli(
        &[
            "--rules",
            "2014",
            "--lib",
            &lib_str,
            "--lib",
            &ov14_str,
            "budget",
            "--party",
            "5,5,5,5",
            "--monsters",
            "troll:2,mage:1",
            "--json",
        ],
        None,
    );
    assert!(
        out_2014_json.status.success(),
        "2014 json budget failed: {}",
        String::from_utf8_lossy(&out_2014_json.stderr)
    );
    let parsed_2014: BudgetReport =
        serde_json::from_slice(&out_2014_json.stdout).expect("valid 2014 budget json");
    let mult_2014 = parsed_2014.multiplier.expect("2014 multiplier");
    assert_eq!(mult_2014.base, 1.25);
    assert_eq!(mult_2014.effective, 1.25);
    assert_eq!(parsed_2014.raw_xp, 5900);
    assert_eq!(parsed_2014.adjusted_xp, 7375);
    assert_eq!(parsed_2014.difficulty, "Hard");

    // 2. Budgets JSON output with --cr standalone
    let out_2024_json = run_cli(
        &[
            "--rules",
            "2024",
            "--lib",
            &lib_str,
            "--lib",
            &ov24_str,
            "budget",
            "--party",
            "5,5,5,5",
            "--cr",
            "10:2,12:1",
            "--json",
        ],
        None,
    );
    assert!(
        out_2024_json.status.success(),
        "2024 json failed: {}",
        String::from_utf8_lossy(&out_2024_json.stderr)
    );
    let parsed: BudgetReport =
        serde_json::from_slice(&out_2024_json.stdout).expect("valid budget json");
    assert_eq!(parsed.ruleset, "2024");
    assert_eq!(parsed.mode, EncounterBudgetMode::Budgets);
    assert_eq!(parsed.party_size, 4);
    assert_eq!(parsed.total_monsters, 3);
    assert_eq!(parsed.raw_xp, 3200);
    assert_eq!(parsed.adjusted_xp, 3200);
    assert!(parsed.multiplier.is_none());
    assert_eq!(parsed.difficulty, "High");
    assert_eq!(parsed.remaining_budget, Some(1200));

    // 3. Combined --monsters and --cr, plus auto-discovery of default `rules/combat` from repo root.
    let out_combined = run_cli(
        &[
            "--rules",
            "2024",
            "--lib",
            &lib_str,
            "--lib",
            &ov24_str,
            "budget",
            "--party",
            "17,17,17,17",
            "--monsters",
            "adult-red-dragon:1",
            "--cr",
            "5:2",
            "--json",
        ],
        Some(&repo_root()),
    );
    assert!(
        out_combined.status.success(),
        "combined budget failed: {}",
        String::from_utf8_lossy(&out_combined.stderr)
    );
    let combined: BudgetReport =
        serde_json::from_slice(&out_combined.stdout).expect("valid combined json");
    assert_eq!(combined.raw_xp, 19000); // 18000 (SRD dragon) + 2*500 (synthetic CR 5)
    assert_eq!(combined.difficulty, "Above High"); // 4*17*220 = 14960
    assert_eq!(combined.remaining_budget, Some(-4040));

    // Auto-discovery from repo root without `--lib` resolves `rules/combat` (verified via `content check`).
    let autodiscover = run_cli(&["--rules", "2024", "content", "check"], Some(&repo_root()));
    assert!(
        autodiscover.status.success(),
        "auto-discovery of rules/combat from repo root failed: {}",
        String::from_utf8_lossy(&autodiscover.stderr)
    );

    // 4. Strictly read-only: running against a temp directory writes zero files.
    let ro_dir = tmp_root.join("ro");
    fs::create_dir_all(&ro_dir).expect("create ro dir");
    let state_path = ro_dir.join("should-not-exist.state.json");
    let out_ro = run_cli(
        &[
            "--state",
            state_path.to_str().expect("utf8 path"),
            "--rules",
            "2014",
            "--lib",
            &lib_str,
            "--lib",
            &ov14_str,
            "budget",
            "--party",
            "5,5",
            "--cr",
            "5:1",
        ],
        Some(&ro_dir),
    );
    assert!(out_ro.status.success());
    assert!(
        !state_path.exists(),
        "budget must never create a state file"
    );
    assert_eq!(
        fs::read_dir(&ro_dir).expect("read ro_dir").count(),
        0,
        "budget must write zero files"
    );

    // 5. Invalid CLI inputs all exit non-zero cleanly.
    for bad_args in [
        vec![
            "--rules", "2024", "--lib", &lib_str, "--lib", &ov24_str, "budget", "--party",
            "5,5,5,5",
        ],
        vec![
            "--rules", "2024", "--lib", &lib_str, "--lib", &ov24_str, "budget", "--party", "0,5",
            "--cr", "1",
        ],
        vec![
            "--rules", "2024", "--lib", &lib_str, "--lib", &ov24_str, "budget", "--party", "21",
            "--cr", "1",
        ],
        vec![
            "--rules", "2024", "--lib", &lib_str, "--lib", &ov24_str, "budget", "--party", "5",
            "--cr", "1/3",
        ],
        vec![
            "--rules", "2024", "--lib", &lib_str, "--lib", &ov24_str, "budget", "--party", "5",
            "--cr", "1:0",
        ],
        vec![
            "--rules",
            "2024",
            "--lib",
            &lib_str,
            "--lib",
            &ov24_str,
            "budget",
            "--party",
            "5",
            "--monsters",
            "troll:0",
        ],
        vec![
            "--rules",
            "2024",
            "--lib",
            &lib_str,
            "--lib",
            &ov24_str,
            "budget",
            "--party",
            "5",
            "--monsters",
            "no-such-monster",
        ],
    ] {
        let out = run_cli(&bad_args, None);
        assert!(
            !out.status.success(),
            "expected failure for args {bad_args:?}, got stdout: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }

    // Parser unit checks.
    assert!(parse_party_levels("").is_err());
    assert!(parse_party_levels("5,abc").is_err());
    assert!(parse_monster_specs("troll:1:2").is_err());
    assert!(parse_cr_specs("31").is_err());
    assert_eq!(
        parse_cr_specs("1/8:4, 5").expect("valid cr specs"),
        vec![
            CrSpec {
                cr: "1/8".into(),
                count: 4
            },
            CrSpec {
                cr: "5".into(),
                count: 1
            },
        ]
    );
    assert_eq!(
        parse_monster_specs("troll:2, mage").expect("valid monster specs"),
        vec![
            MonsterSpec {
                id: "troll".into(),
                count: 2
            },
            MonsterSpec {
                id: "mage".into(),
                count: 1
            },
        ]
    );

    let _ = fs::remove_dir_all(&tmp_root);
}

#[test]
fn high_precision_multiplier_text_and_json_match_computed_adjusted_xp() {
    let mut rules = synthetic_thresholds_rules();
    rules
        .multipliers
        .as_mut()
        .expect("synthetic thresholds multipliers")
        .steps[2] = 1.03125;

    let mut reg = load_edition("2014");
    reg.rules.encounter_budget = Some(rules.clone());
    let check_report = content::check(&reg);
    let errors: Vec<String> = check_report.errors().map(|e| e.message.clone()).collect();
    assert!(
        errors.is_empty(),
        "high-precision multiplier rules should pass content check: {errors:?}"
    );

    let report = evaluate_budget(
        &reg,
        &BudgetRequest {
            party_levels: vec![5, 5, 5, 5],
            monsters: vec![],
            crs: vec![CrSpec {
                cr: "20".into(),
                count: 3,
            }],
        },
    )
    .expect("evaluate high-precision multiplier");
    assert_eq!(report.raw_xp, 6000);
    assert_eq!(report.adjusted_xp, 6188);
    let mult = report.multiplier.as_ref().expect("multiplier");
    assert_eq!(mult.base, 1.03125);
    assert_eq!(mult.effective, 1.03125);

    let rendered = format_budget_report(&report);
    assert!(
        rendered.contains("Multiplier: x1.03125 (base x1.03125, 3 monster(s))"),
        "{rendered}"
    );
    assert!(rendered.contains("Adjusted XP: 6188 XP"), "{rendered}");

    // Cross-check CLI text and JSON output with the same synthetic overlay.
    let lib_str = combat_lib_root().to_string_lossy().into_owned();
    let tmp_root = std::env::temp_dir().join(format!(
        "combat-sim-budget-prec-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&tmp_root);
    let overlay = write_synthetic_overlay(&tmp_root.join("ov14-prec"), &rules);
    let ov_str = overlay.to_string_lossy().into_owned();

    let out_text = run_cli(
        &[
            "--rules", "2014", "--lib", &lib_str, "--lib", &ov_str, "budget", "--party", "5,5,5,5",
            "--cr", "20:3",
        ],
        None,
    );
    assert!(
        out_text.status.success(),
        "cli text failed: {}",
        String::from_utf8_lossy(&out_text.stderr)
    );
    let text = String::from_utf8_lossy(&out_text.stdout);
    assert!(
        text.contains("Multiplier: x1.03125 (base x1.03125, 3 monster(s))"),
        "{text}"
    );
    assert!(text.contains("Adjusted XP: 6188 XP"), "{text}");

    let out_json = run_cli(
        &[
            "--rules", "2014", "--lib", &lib_str, "--lib", &ov_str, "budget", "--party", "5,5,5,5",
            "--cr", "20:3", "--json",
        ],
        None,
    );
    assert!(
        out_json.status.success(),
        "cli json failed: {}",
        String::from_utf8_lossy(&out_json.stderr)
    );
    let parsed: BudgetReport =
        serde_json::from_slice(&out_json.stdout).expect("valid high-precision json");
    let parsed_mult = parsed.multiplier.expect("json multiplier");
    assert_eq!(parsed_mult.base, 1.03125);
    assert_eq!(parsed_mult.effective, 1.03125);
    assert_eq!(parsed.raw_xp, 6000);
    assert_eq!(parsed.adjusted_xp, 6188);

    let _ = fs::remove_dir_all(&tmp_root);
}
