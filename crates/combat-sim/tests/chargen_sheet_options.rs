//! Data validation tests for `rules/chargen/sheet-options.yaml`.
//!
//! Ensures 2014 and 2024 `fighting_style_classes` only grant class-legal,
//! SRD-verified fighting styles (in particular, 2024 Fighter does not receive
//! `blessed-warrior` or `druidic-warrior`, Paladin adds only `blessed-warrior`,
//! and Ranger adds only `druidic-warrior`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct SheetOptions {
    fighting_styles: BTreeMap<String, FightingStyleDef>,
    fighting_style_classes: BTreeMap<String, BTreeMap<String, FightingStyleClassRule>>,
}

#[derive(Debug, Deserialize)]
struct FightingStyleDef {
    rulesets: Vec<String>,
    srd: bool,
}

#[derive(Debug, Deserialize)]
struct FightingStyleClassRule {
    level: u32,
    allowed: Vec<String>,
}

#[test]
fn sheet_options_fighting_style_classes_enforce_edition_and_class_boundaries() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rules/chargen/sheet-options.yaml");
    let raw = fs::read_to_string(&path).expect("read rules/chargen/sheet-options.yaml");
    let opts: SheetOptions = serde_norway::from_str(&raw).expect("parse sheet-options.yaml");

    let expected_2014: &[(&str, u32, &[&str])] = &[
        (
            "fighter",
            1,
            &[
                "archery",
                "defense",
                "dueling",
                "great-weapon-fighting",
                "protection",
                "two-weapon-fighting",
            ],
        ),
        (
            "paladin",
            2,
            &["defense", "dueling", "great-weapon-fighting", "protection"],
        ),
        (
            "ranger",
            2,
            &["archery", "defense", "dueling", "two-weapon-fighting"],
        ),
    ];

    let expected_2024: &[(&str, u32, &[&str])] = &[
        (
            "fighter",
            1,
            &[
                "archery",
                "defense",
                "great-weapon-fighting",
                "two-weapon-fighting",
            ],
        ),
        (
            "paladin",
            2,
            &[
                "archery",
                "defense",
                "great-weapon-fighting",
                "two-weapon-fighting",
                "blessed-warrior",
            ],
        ),
        (
            "ranger",
            2,
            &[
                "archery",
                "defense",
                "great-weapon-fighting",
                "two-weapon-fighting",
                "druidic-warrior",
            ],
        ),
    ];

    for (edition, expected_classes) in [("2014", expected_2014), ("2024", expected_2024)] {
        let edition_map = opts
            .fighting_style_classes
            .get(edition)
            .unwrap_or_else(|| panic!("missing fighting_style_classes.{edition}"));
        assert_eq!(
            edition_map.len(),
            expected_classes.len(),
            "unexpected class count for {edition}"
        );
        for (class_id, expected_level, expected_allowed) in expected_classes {
            let rule = edition_map
                .get(*class_id)
                .unwrap_or_else(|| panic!("missing {edition}.{class_id}"));
            assert_eq!(
                rule.level, *expected_level,
                "{edition}.{class_id} grant level"
            );
            let expected_vec: Vec<String> =
                expected_allowed.iter().map(|s| (*s).to_string()).collect();
            assert_eq!(
                rule.allowed, expected_vec,
                "{edition}.{class_id} allowed fighting styles"
            );
            for style_id in &rule.allowed {
                let style = opts.fighting_styles.get(style_id).unwrap_or_else(|| {
                    panic!("{edition}.{class_id} references unknown fighting style `{style_id}`")
                });
                assert!(
                    style.srd,
                    "{edition}.{class_id} style `{style_id}` must be SRD-verified"
                );
                assert!(
                    style.rulesets.iter().any(|r| r == edition),
                    "{edition}.{class_id} style `{style_id}` must list ruleset `{edition}`"
                );
            }
        }
    }
}
