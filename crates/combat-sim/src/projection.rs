//! Three-state player-facing projection with zero file I/O.
//!
//! Enforces strict visibility boundaries per controlling player:
//! - Only `controlled_combatants` contribute perception (uncontrolled PCs,
//!   NPCs, and other party members are NEVER merged).
//! - Every grid cell and ToTM zone is classified as [`KnowledgeState::Visible`],
//!   [`KnowledgeState::ExploredUnseen`], or [`KnowledgeState::Unexplored`].
//! - Unidentified non-controlled combatants use anonymous tokens and
//!   appearance descriptions without reading `identified.yaml`.
//! - Projection never mutates `EncounterState` or `PlayerObservationMemory`;
//!   newly observed static snapshots are returned in [`PlayerObservationDelta`]
//!   so the server can commit them explicitly.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::content::schema::{Cover, Light, Obscurement, ZoneTag};
use crate::engine::{can_see, locates_by_tremorsense, parse_senses, Visibility};
use crate::memory::{CombatEvent, PendingContinuationState, PublicReactionNotice};
use crate::player::generic_appearance;
use crate::space::{AreaShape, Position, Space, SpaceView};
use crate::state::{CombatantState, EncounterState, ZoneOrigin};

/// Three-state player knowledge classification for map tiles and zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeState {
    Visible,
    ExploredUnseen,
    Unexplored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectionMode {
    Grid,
    Zones,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectedDoorState {
    Open,
    Locked,
}

/// Static snapshot of a previously observed grid cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedCellSnapshot {
    pub x: i32,
    pub y: i32,
    pub wall: bool,
    pub difficult: bool,
    pub cover: String,
    pub elevation_ft: i32,
}

/// Static snapshot of a previously observed ToTM zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedZoneSnapshot {
    pub id: String,
    pub display_name: String,
    pub cover: String,
    pub elevation_ft: i32,
}

/// Static snapshot of a previously observed ToTM edge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservedEdgeSnapshot {
    pub a: String,
    pub b: String,
    pub distance_ft: i32,
    pub difficult: bool,
    pub one_way: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub door_state: Option<ProjectedDoorState>,
}

/// Server-persisted per-player observation memory (read-only during projection).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerObservationMemory {
    #[serde(default)]
    pub cells: BTreeMap<(i32, i32), ObservedCellSnapshot>,
    #[serde(default)]
    pub zones: BTreeMap<String, ObservedZoneSnapshot>,
    #[serde(default)]
    pub edges: BTreeMap<(String, String), ObservedEdgeSnapshot>,
}

impl PlayerObservationMemory {
    /// Apply a computed observation delta to produce an updated memory snapshot.
    pub fn apply(&mut self, delta: &PlayerObservationDelta) {
        for cell in &delta.observed_cells {
            self.cells.insert((cell.x, cell.y), cell.clone());
        }
        for zone in &delta.observed_zones {
            self.zones.insert(zone.id.clone(), zone.clone());
        }
        for edge in &delta.observed_edges {
            self.edges
                .insert((edge.a.clone(), edge.b.clone()), edge.clone());
        }
    }
}

/// Observation updates returned separately from the read-only player view.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerObservationDelta {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed_cells: Vec<ObservedCellSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed_zones: Vec<ObservedZoneSnapshot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observed_edges: Vec<ObservedEdgeSnapshot>,
}

impl PlayerObservationDelta {
    pub fn is_empty(&self) -> bool {
        self.observed_cells.is_empty()
            && self.observed_zones.is_empty()
            && self.observed_edges.is_empty()
    }
}

/// Optional preview queries requested alongside the projection.
#[derive(Debug, Clone, Default)]
pub struct PreviewRequest {
    /// Controlled combatant name for reachable/path previews.
    pub actor: Option<String>,
    /// Max movement budget in feet for reachability preview.
    pub move_budget_ft: Option<i32>,
    /// Destination for path preview.
    pub path_to: Option<Position>,
    /// Center + radius (feet) for AoE preview.
    pub aoe: Option<AoePreviewQuery>,
}

#[derive(Debug, Clone)]
pub struct AoePreviewQuery {
    pub shape: AreaShape,
    pub origin: Position,
    pub radius_ft: i32,
}

/// Inputs for building a player-facing projection (zero file I/O).
pub struct PlayerViewInput<'a> {
    pub state: &'a EncounterState,
    /// Only these combatants contribute sight/senses and expose full stats.
    pub controlled_combatants: BTreeSet<String>,
    /// Explicit known/identified names or creature IDs (no `identified.yaml`).
    pub identified_ids: BTreeSet<String>,
    /// Explicit appearance overrides keyed by creature id/name (lowercased).
    pub appearances: BTreeMap<String, String>,
    /// Known fact keys already revealed to this player.
    pub known_facts: BTreeSet<String>,
    /// Read-only snapshot of prior observations.
    pub last_observed: &'a PlayerObservationMemory,
    /// Optional pending continuation (only public notice exposed if controlled).
    pub pending: Option<&'a PendingContinuationState>,
    /// Optional movement / AoE preview requests constrained to player view.
    pub preview: Option<&'a PreviewRequest>,
    /// Optional structured events to filter alongside the snapshot.
    pub events: &'a [CombatEvent],
}

/// Read-only projected cell for grid scenes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedCell {
    pub x: i32,
    pub y: i32,
    pub knowledge: KnowledgeState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wall: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub difficult: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elevation_ft: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obscured: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ProjectedObject>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_zones: Vec<ProjectedActiveZone>,
}

/// Read-only projected ToTM zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedZone {
    pub id: String,
    pub knowledge: KnowledgeState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elevation_ft: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obscured: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<ProjectedObject>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active_zones: Vec<ProjectedActiveZone>,
}

/// Read-only projected edge between two ToTM zones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedEdge {
    pub a: String,
    pub b: String,
    pub distance_ft: i32,
    pub difficult: bool,
    pub one_way: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub door_state: Option<ProjectedDoorState>,
    pub knowledge: KnowledgeState,
}

/// Public view of a scene object (omits internal IDs and asset IDs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedObject {
    pub token: String,
    pub display_name: String,
}

/// Public view of an active persistent zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedActiveZone {
    pub token: String,
    pub shape: String,
    pub size_ft: i32,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

/// Read-only combatant entry for the player view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedCombatant {
    pub token: String,
    pub display_name: String,
    pub is_controlled: bool,
    pub unidentified: bool,
    pub position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<[i32; 2]>,
    pub footprint: [u32; 2],
    pub altitude_ft: i32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<String>,
    /// Present ONLY for controlled combatants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hp: Option<i32>,
    /// Present ONLY for controlled combatants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_hp: Option<i32>,
    /// Present ONLY for controlled combatants.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temp_hp: Option<i32>,
    /// Present ONLY for controlled combatants.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resources: BTreeMap<String, i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedAction {
    pub actor: String,
    pub id: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedPreviews {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reachable: Vec<Position>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<Position>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aoe_affected: Vec<Position>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aoe_targets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedEvent {
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerActiveTurn {
    pub token: String,
    pub display_name: String,
}

/// Complete read-only player view returned by [`project_player_view`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerViewOutput {
    pub mode: ProjectionMode,
    pub round: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_turn: Option<PlayerActiveTurn>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<ProjectedCell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zones: Vec<ProjectedZone>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<ProjectedEdge>,
    pub combatants: Vec<ProjectedCombatant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending_reaction: Option<PublicReactionNotice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_actions: Vec<ProjectedAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previews: Option<ProjectedPreviews>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<ProjectedEvent>,
    /// Separate delta of newly perceived static terrain/doors for optional persistence.
    pub observation_delta: PlayerObservationDelta,
}

/// Build a strict three-state player projection without mutating state or memory.
pub fn project_player_view(input: &PlayerViewInput<'_>) -> PlayerViewOutput {
    let state = input.state;
    let controlled_lower: BTreeSet<String> = input
        .controlled_combatants
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();

    let observers: Vec<usize> = state
        .combatants
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            controlled_lower.contains(&c.name.to_ascii_lowercase()) && c.is_active() && !c.dormant
        })
        .map(|(i, _)| i)
        .collect();

    let is_controlled =
        |c: &CombatantState| controlled_lower.contains(&c.name.to_ascii_lowercase());

    let identified_lower: BTreeSet<String> = input
        .identified_ids
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();

    let appearances_lower: BTreeMap<String, String> = input
        .appearances
        .iter()
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.clone()))
        .collect();

    let mut visible_cell_set = BTreeSet::new();
    let mut visible_zone_set = BTreeSet::new();
    let mode = match state.space() {
        Some(SpaceView::Grid(grid_space)) => {
            let grid = grid_space.map();
            for y in 0..grid.height {
                for x in 0..grid.width {
                    if observers
                        .iter()
                        .any(|&obs| can_observer_see_cell(state, &grid_space, obs, x, y))
                    {
                        visible_cell_set.insert((x, y));
                    }
                }
            }
            ProjectionMode::Grid
        }
        Some(SpaceView::Zones(_)) | None => {
            if let Some(scene) = state.scene.as_deref() {
                for &obs in &observers {
                    let obs_zone = &state.combatants[obs].zone;
                    visible_zone_set.insert(obs_zone.clone());
                    for edge in &scene.edges {
                        let door_locked = edge.door.as_ref().is_some_and(|d| d.locked);
                        if door_locked {
                            continue;
                        }
                        if edge.a == *obs_zone {
                            visible_zone_set.insert(edge.b.clone());
                        } else if !edge.one_way && edge.b == *obs_zone {
                            visible_zone_set.insert(edge.a.clone());
                        }
                    }
                }
            }
            ProjectionMode::Zones
        }
    };

    let mut visible_indices = BTreeSet::new();
    for (idx, c) in state.combatants.iter().enumerate() {
        if c.dormant {
            continue;
        }
        if is_controlled(c) {
            visible_indices.insert(idx);
            continue;
        }
        let in_visible_region = match mode {
            ProjectionMode::Grid => c
                .cell()
                .is_some_and(|[x, y]| visible_cell_set.contains(&(x, y))),
            ProjectionMode::Zones => visible_zone_set.contains(&c.zone),
        };
        if observers.iter().any(|&obs| {
            let seen = in_visible_region && {
                let view = can_see(state, obs, idx);
                matches!(
                    view.visibility,
                    Visibility::Clear | Visibility::LightlyObscured
                )
            };
            seen || locates_by_tremorsense(state, obs, idx)
        }) {
            visible_indices.insert(idx);
        }
    }

    let mut unit_counter = 0usize;
    let mut name_replacements: Vec<(String, String)> = Vec::new();
    let mut token_by_idx: BTreeMap<usize, (String, String)> = BTreeMap::new();
    let mut combatants_out = Vec::new();

    for &idx in &visible_indices {
        let c = &state.combatants[idx];
        let controlled = is_controlled(c);
        unit_counter += 1;
        let (display_name, unidentified) = if controlled {
            (c.name.clone(), false)
        } else {
            resolve_display_name(c, &identified_lower, &appearances_lower)
        };
        let token = if controlled {
            format!("pc-{unit_counter}")
        } else {
            format!("unit-{unit_counter}")
        };
        if !controlled && unidentified {
            name_replacements.push((c.name.clone(), display_name.clone()));
        }
        token_by_idx.insert(idx, (token.clone(), display_name.clone()));

        let footprint = c
            .pose
            .map(|p| p.footprint)
            .or(c.footprint)
            .unwrap_or_else(|| crate::space::Footprint::for_size(c.effective_size(&state.content)));
        let altitude_ft = c.vertical_state().altitude_ft;
        let cell = c.cell();
        let position = match cell {
            Some([x, y]) => format!("({x},{y})"),
            None => c.zone.clone(),
        };
        let conditions = c.conditions.iter().map(|ac| ac.condition.clone()).collect();
        let resources = if controlled {
            c.resources
                .iter()
                .map(|(k, v)| (k.clone(), v.current))
                .collect()
        } else {
            BTreeMap::new()
        };

        combatants_out.push(ProjectedCombatant {
            token,
            display_name,
            is_controlled: controlled,
            unidentified,
            position,
            cell,
            footprint: [footprint.width, footprint.depth],
            altitude_ft,
            conditions,
            hp: controlled.then_some(c.hp),
            max_hp: controlled.then_some(c.max_hp),
            temp_hp: controlled.then_some(c.temp_hp),
            resources,
        });
    }

    // Also mask removed/unseen combatant names in events so event text cannot leak them.
    for c in &state.combatants {
        if !is_controlled(c) && !name_replacements.iter().any(|(real, _)| real == &c.name) {
            let (masked, unidentified) =
                resolve_display_name(c, &identified_lower, &appearances_lower);
            if unidentified {
                name_replacements.push((c.name.clone(), masked));
            }
        }
    }
    name_replacements.sort_by_key(|(real, _)| std::cmp::Reverse(real.chars().count()));

    let active_turn = if state.round > 0 {
        state.initiative.get(state.turn).and_then(|&idx| {
            token_by_idx
                .get(&idx)
                .map(|(token, display_name)| PlayerActiveTurn {
                    token: token.clone(),
                    display_name: display_name.clone(),
                })
        })
    } else {
        None
    };

    let mut delta = PlayerObservationDelta::default();
    let mut cells_out = Vec::new();
    let mut zones_out = Vec::new();
    let mut edges_out = Vec::new();
    match state.space() {
        Some(SpaceView::Grid(grid_space)) => {
            let scene = state.scene.as_deref();
            let grid = grid_space.map();
            let scene_light = scene.and_then(|s| s.light).unwrap_or(Light::Bright);
            let scene_obscured = scene.and_then(|s| s.obscured).unwrap_or(Obscurement::None);

            for y in 0..grid.height {
                for x in 0..grid.width {
                    if visible_cell_set.contains(&(x, y)) {
                        let cell_def = grid.cell_at(x, y);
                        let wall = cell_def.is_some_and(|d| d.wall);
                        let difficult = cell_def.is_some_and(|d| d.difficult);
                        let cover =
                            cover_name(cell_def.map_or(Cover::None, |d| d.cover)).to_string();
                        let elevation_ft = cell_def.and_then(|d| d.elevation).unwrap_or(0);
                        let snap = ObservedCellSnapshot {
                            x,
                            y,
                            wall,
                            difficult,
                            cover: cover.clone(),
                            elevation_ft,
                        };
                        if input.last_observed.cells.get(&(x, y)) != Some(&snap) {
                            delta.observed_cells.push(snap);
                        }
                        let cell_zone = grid.zone_at(x, y);
                        let objects = scene
                            .map(|s| {
                                s.objects
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, obj)| {
                                        cell_zone.as_deref() == Some(obj.zone.as_str())
                                    })
                                    .map(|(oi, obj)| ProjectedObject {
                                        token: format!("obj-{}", oi + 1),
                                        display_name: obj
                                            .name
                                            .clone()
                                            .unwrap_or_else(|| "object".to_string()),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let active_zones = visible_zones_at_position(
                            state,
                            &Position::Cell { x, y },
                            &name_replacements,
                        );
                        cells_out.push(ProjectedCell {
                            x,
                            y,
                            knowledge: KnowledgeState::Visible,
                            wall: Some(wall),
                            difficult: Some(difficult),
                            cover: Some(cover),
                            elevation_ft: Some(elevation_ft),
                            light: Some(light_name(scene_light).to_string()),
                            obscured: Some(obscurement_name(scene_obscured).to_string()),
                            objects,
                            active_zones,
                        });
                    } else if let Some(prev) = input.last_observed.cells.get(&(x, y)) {
                        // Explored but currently unseen: static snapshot only.
                        cells_out.push(ProjectedCell {
                            x,
                            y,
                            knowledge: KnowledgeState::ExploredUnseen,
                            wall: Some(prev.wall),
                            difficult: Some(prev.difficult),
                            cover: Some(prev.cover.clone()),
                            elevation_ft: Some(prev.elevation_ft),
                            light: None,
                            obscured: None,
                            objects: Vec::new(),
                            active_zones: Vec::new(),
                        });
                    } else {
                        // Unexplored placeholder: no terrain, light, objects, or asset IDs.
                        cells_out.push(ProjectedCell {
                            x,
                            y,
                            knowledge: KnowledgeState::Unexplored,
                            wall: None,
                            difficult: None,
                            cover: None,
                            elevation_ft: None,
                            light: None,
                            obscured: None,
                            objects: Vec::new(),
                            active_zones: Vec::new(),
                        });
                    }
                }
            }
        }
        Some(SpaceView::Zones(_)) | None => {
            if let Some(scene) = state.scene.as_deref() {
                for zone in &scene.zones {
                    if visible_zone_set.contains(&zone.id) {
                        let display_name = zone.name.clone().unwrap_or_else(|| zone.id.clone());
                        let cover = cover_name(zone.cover).to_string();
                        let elevation_ft = zone.elevation.unwrap_or(0);
                        let snap = ObservedZoneSnapshot {
                            id: zone.id.clone(),
                            display_name: display_name.clone(),
                            cover: cover.clone(),
                            elevation_ft,
                        };
                        if input.last_observed.zones.get(&zone.id) != Some(&snap) {
                            delta.observed_zones.push(snap);
                        }
                        let objects = scene
                            .objects
                            .iter()
                            .enumerate()
                            .filter(|(_, obj)| obj.zone == zone.id)
                            .map(|(oi, obj)| ProjectedObject {
                                token: format!("obj-{}", oi + 1),
                                display_name: obj
                                    .name
                                    .clone()
                                    .unwrap_or_else(|| "object".to_string()),
                            })
                            .collect();
                        let active_zones = visible_zones_at_position(
                            state,
                            &Position::Zone {
                                zone: zone.id.clone(),
                            },
                            &name_replacements,
                        );
                        zones_out.push(ProjectedZone {
                            id: zone.id.clone(),
                            knowledge: KnowledgeState::Visible,
                            display_name: Some(display_name),
                            cover: Some(cover),
                            elevation_ft: Some(elevation_ft),
                            light: Some(
                                light_name(zone.light.or(scene.light).unwrap_or(Light::Bright))
                                    .to_string(),
                            ),
                            obscured: Some(
                                obscurement_name(
                                    zone.obscured.or(scene.obscured).unwrap_or_default(),
                                )
                                .to_string(),
                            ),
                            objects,
                            active_zones,
                        });
                    } else if let Some(prev) = input.last_observed.zones.get(&zone.id) {
                        zones_out.push(ProjectedZone {
                            id: zone.id.clone(),
                            knowledge: KnowledgeState::ExploredUnseen,
                            display_name: Some(prev.display_name.clone()),
                            cover: Some(prev.cover.clone()),
                            elevation_ft: Some(prev.elevation_ft),
                            light: None,
                            obscured: None,
                            objects: Vec::new(),
                            active_zones: Vec::new(),
                        });
                    }
                    // Unexplored ToTM zones are omitted so internal topology and IDs never leak.
                }

                for edge in &scene.edges {
                    let a_vis = visible_zone_set.contains(&edge.a);
                    let b_vis = visible_zone_set.contains(&edge.b);
                    let door_state = edge.door.as_ref().map(|d| {
                        if d.locked {
                            ProjectedDoorState::Locked
                        } else {
                            ProjectedDoorState::Open
                        }
                    });
                    if a_vis || b_vis {
                        // Do not leak a closed door's far endpoint if neither previously observed nor visible.
                        let b_known = b_vis || input.last_observed.zones.contains_key(&edge.b);
                        let a_known = a_vis || input.last_observed.zones.contains_key(&edge.a);
                        if !a_known || !b_known {
                            continue;
                        }
                        let snap = ObservedEdgeSnapshot {
                            a: edge.a.clone(),
                            b: edge.b.clone(),
                            distance_ft: edge.distance,
                            difficult: edge.difficult,
                            one_way: edge.one_way,
                            door_state,
                        };
                        if input
                            .last_observed
                            .edges
                            .get(&(edge.a.clone(), edge.b.clone()))
                            != Some(&snap)
                        {
                            delta.observed_edges.push(snap);
                        }
                        edges_out.push(ProjectedEdge {
                            a: edge.a.clone(),
                            b: edge.b.clone(),
                            distance_ft: edge.distance,
                            difficult: edge.difficult,
                            one_way: edge.one_way,
                            door_state,
                            knowledge: KnowledgeState::Visible,
                        });
                    } else if let Some(prev) = input
                        .last_observed
                        .edges
                        .get(&(edge.a.clone(), edge.b.clone()))
                    {
                        edges_out.push(ProjectedEdge {
                            a: prev.a.clone(),
                            b: prev.b.clone(),
                            distance_ft: prev.distance_ft,
                            difficult: prev.difficult,
                            one_way: prev.one_way,
                            door_state: prev.door_state,
                            knowledge: KnowledgeState::ExploredUnseen,
                        });
                    }
                }
            }
        }
    }

    let pending_reaction = input.pending.and_then(|cont| {
        if controlled_lower.contains(&cont.window.who.to_ascii_lowercase()) {
            Some(cont.public_notice())
        } else {
            None
        }
    });

    let mut available_actions = Vec::new();
    for &idx in &observers {
        let c = &state.combatants[idx];
        if let Some(attacks) = &c.creature.attacks {
            for atk in attacks {
                available_actions.push(ProjectedAction {
                    actor: c.name.clone(),
                    id: atk.id.clone(),
                    kind: "attack".to_string(),
                });
            }
        }
        if let Some(actions) = &c.creature.actions {
            for act in actions {
                available_actions.push(ProjectedAction {
                    actor: c.name.clone(),
                    id: act.id().to_string(),
                    kind: "ability".to_string(),
                });
            }
        }
    }

    let previews = input.preview.map(|req| {
        build_previews(
            state,
            mode,
            &visible_cell_set,
            &visible_zone_set,
            &visible_indices,
            &token_by_idx,
            input.last_observed,
            &controlled_lower,
            req,
        )
    });

    let events = project_events(
        input.events,
        &controlled_lower,
        &visible_indices,
        state,
        &name_replacements,
    );

    PlayerViewOutput {
        mode,
        round: state.round,
        active_turn,
        cells: cells_out,
        zones: zones_out,
        edges: edges_out,
        combatants: combatants_out,
        pending_reaction,
        available_actions,
        previews,
        events,
        observation_delta: delta,
    }
}

fn can_observer_see_cell(
    state: &EncounterState,
    grid_space: &crate::space::GridSpace<'_>,
    observer: usize,
    x: i32,
    y: i32,
) -> bool {
    let obs_pos = state.combatants[observer].position_ref();
    let target_pos = Position::Cell { x, y };
    if let Some([ox, oy]) = state.combatants[observer].cell() {
        if ox == x && oy == y {
            return true;
        }
    }
    if grid_space.cover(obs_pos.as_ref(), &target_pos) == Cover::Total {
        return false;
    }
    let Some(distance) = grid_space.distance(obs_pos.as_ref(), &target_pos) else {
        return false;
    };
    let senses = parse_senses(state.combatants[observer].creature.senses.as_deref());
    let light = grid_space.light_at(&target_pos);
    if light == Light::Dark {
        let in_darkvision = senses.darkvision.is_some_and(|r| distance <= r);
        let in_blindsight = senses.blindsight.is_some_and(|r| distance <= r);
        let in_truesight = senses.truesight.is_some_and(|r| distance <= r);
        return in_darkvision || in_blindsight || in_truesight;
    }
    true
}

fn resolve_display_name(
    c: &CombatantState,
    identified_lower: &BTreeSet<String>,
    appearances_lower: &BTreeMap<String, String>,
) -> (String, bool) {
    let keys = [
        c.name.to_ascii_lowercase(),
        c.creature.display_name().to_ascii_lowercase(),
        c.creature.id.to_ascii_lowercase(),
    ];
    if keys
        .iter()
        .any(|k| !k.is_empty() && identified_lower.contains(k))
    {
        return (c.name.clone(), false);
    }
    for key in &keys {
        if let Some(app) = appearances_lower.get(key) {
            if !app.trim().is_empty() {
                return (app.trim().to_string(), true);
            }
        }
    }
    if let Some(app) = c
        .creature
        .appearance
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        return (app.to_string(), true);
    }
    (generic_appearance(&c.creature), true)
}

fn visible_zones_at_position(
    state: &EncounterState,
    pos: &Position,
    replacements: &[(String, String)],
) -> Vec<ProjectedActiveZone> {
    let mut out = Vec::new();
    for (idx, zone) in state.zones.iter().enumerate() {
        let inside = crate::engine::position_in_zone_with_origin(state, zone, pos, 0, None, None)
            .unwrap_or(false);
        if !inside {
            continue;
        }
        let (shape, size_ft) = match &zone.geometry {
            crate::state::ZoneGeometry::Area { shape, size_ft, .. } => {
                (format!("{shape:?}").to_ascii_lowercase(), *size_ft)
            }
            crate::state::ZoneGeometry::Wall {
                length_ft, ring, ..
            } => (
                if *ring {
                    "ring-wall".to_string()
                } else {
                    "wall".to_string()
                },
                *length_ft,
            ),
        };
        let origin = match &zone.origin {
            ZoneOrigin::Caster { name } => mask_line(name, replacements),
            ZoneOrigin::Fixed { position, .. } => match position {
                Position::Cell { x, y } => format!("({x},{y})"),
                Position::Zone { zone } => zone.clone(),
            },
        };
        let tags = zone
            .tags
            .iter()
            .map(|t| zone_tag_name(*t).to_string())
            .collect();
        out.push(ProjectedActiveZone {
            token: format!("zone-{}", idx + 1),
            shape,
            size_ft,
            origin,
            tags,
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_previews(
    state: &EncounterState,
    mode: ProjectionMode,
    visible_cells: &BTreeSet<(i32, i32)>,
    visible_zones: &BTreeSet<String>,
    visible_indices: &BTreeSet<usize>,
    token_by_idx: &BTreeMap<usize, (String, String)>,
    last_observed: &PlayerObservationMemory,
    controlled_lower: &BTreeSet<String>,
    req: &PreviewRequest,
) -> ProjectedPreviews {
    let mut reachable = Vec::new();
    let mut path = Vec::new();
    let mut aoe_affected = Vec::new();
    let mut aoe_targets = Vec::new();

    let is_known_pos = |pos: &Position| match pos {
        Position::Cell { x, y } => {
            visible_cells.contains(&(*x, *y)) || last_observed.cells.contains_key(&(*x, *y))
        }
        Position::Zone { zone } => {
            visible_zones.contains(zone) || last_observed.zones.contains_key(zone)
        }
    };

    if let (Some(actor_name), Some(space)) = (req.actor.as_deref(), state.space()) {
        if controlled_lower.contains(&actor_name.trim().to_ascii_lowercase()) {
            if let Ok(actor_idx) = state.find_index(actor_name) {
                let origin = state.combatants[actor_idx].position();
                if let Some(budget) = req.move_budget_ft {
                    match mode {
                        ProjectionMode::Grid => {
                            for &(x, y) in visible_cells {
                                let pos = Position::Cell { x, y };
                                if space
                                    .travel_distance(&origin, &pos)
                                    .is_some_and(|d| d <= budget)
                                {
                                    reachable.push(pos);
                                }
                            }
                        }
                        ProjectionMode::Zones => {
                            for zone_id in visible_zones {
                                let pos = Position::Zone {
                                    zone: zone_id.clone(),
                                };
                                if space
                                    .travel_distance(&origin, &pos)
                                    .is_some_and(|d| d <= budget)
                                {
                                    reachable.push(pos);
                                }
                            }
                        }
                    }
                }
                if let Some(dest) = req.path_to.as_ref() {
                    if is_known_pos(dest) {
                        if let Some(steps) = space.move_route(&origin, dest, &[]) {
                            if steps.iter().all(|s| is_known_pos(&s.position)) {
                                path = steps.into_iter().map(|s| s.position).collect();
                            }
                        }
                    }
                }
            }
        }
    }

    if let (Some(aoe), Some(space)) = (req.aoe.as_ref(), state.space()) {
        if is_known_pos(&aoe.origin) {
            let candidates = space.area_positions(&aoe.origin, aoe.radius_ft);
            for pos in candidates {
                if is_known_pos(&pos) {
                    aoe_affected.push(pos);
                }
            }
            for &idx in visible_indices {
                let c_pos = state.combatants[idx].position();
                if aoe_affected.contains(&c_pos) {
                    if let Some((token, _)) = token_by_idx.get(&idx) {
                        aoe_targets.push(token.clone());
                    }
                }
            }
        }
    }

    ProjectedPreviews {
        reachable,
        path,
        aoe_affected,
        aoe_targets,
    }
}

fn project_events(
    events: &[CombatEvent],
    controlled_lower: &BTreeSet<String>,
    visible_indices: &BTreeSet<usize>,
    state: &EncounterState,
    replacements: &[(String, String)],
) -> Vec<ProjectedEvent> {
    let visible_names: BTreeSet<String> = visible_indices
        .iter()
        .map(|&i| state.combatants[i].name.to_ascii_lowercase())
        .collect();
    events
        .iter()
        .filter(|ev| {
            if !ev.is_public {
                return false;
            }
            let actor_ok = ev.actor.as_ref().is_none_or(|a| {
                let al = a.to_ascii_lowercase();
                controlled_lower.contains(&al) || visible_names.contains(&al)
            });
            let target_ok = ev.target.as_ref().is_none_or(|t| {
                let tl = t.to_ascii_lowercase();
                controlled_lower.contains(&tl) || visible_names.contains(&tl)
            });
            actor_ok && target_ok
        })
        .map(|ev| ProjectedEvent {
            kind: format!("{:?}", ev.kind).to_ascii_lowercase(),
            detail: mask_line(&ev.detail, replacements),
        })
        .collect()
}

fn mask_line(line: &str, replacements: &[(String, String)]) -> String {
    let mut out = line.to_string();
    for (real, masked) in replacements {
        out = out.replace(real, masked);
    }
    out
}

fn light_name(light: Light) -> &'static str {
    match light {
        Light::Bright => "bright",
        Light::Dim => "dim",
        Light::Dark => "dark",
    }
}

fn obscurement_name(obs: Obscurement) -> &'static str {
    match obs {
        Obscurement::None => "none",
        Obscurement::Light => "light",
        Obscurement::Heavy => "heavy",
    }
}

fn cover_name(cover: Cover) -> &'static str {
    match cover {
        Cover::None => "none",
        Cover::Half => "half",
        Cover::ThreeQuarters => "3/4",
        Cover::Total => "total",
    }
}

fn zone_tag_name(tag: ZoneTag) -> &'static str {
    match tag {
        ZoneTag::DifficultTerrain => "difficult_terrain",
        ZoneTag::SpeedHalved => "speed_halved",
        ZoneTag::LightlyObscured => "lightly_obscured",
        ZoneTag::HeavilyObscured => "heavily_obscured",
        ZoneTag::Opaque => "opaque",
        ZoneTag::BlocksMovement => "blocks_movement",
        ZoneTag::MagicalDarkness => "magical_darkness",
        ZoneTag::Silenced => "silenced",
        ZoneTag::BrightLight => "bright_light",
    }
}
