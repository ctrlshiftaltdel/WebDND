//! Three-state player-facing projection with zero file I/O.
//!
//! Enforces strict visibility boundaries per controlling player:
//! - Only `controlled_combatants` contribute perception (uncontrolled PCs,
//!   NPCs, and other party members are NEVER merged).
//! - Every grid cell and ToTM zone is classified as [`KnowledgeState::Visible`],
//!   [`KnowledgeState::ExploredUnseen`], or [`KnowledgeState::Unexplored`] using
//!   the engine's light, obscurement, cover, door, and sense rules.
//! - Distinguishes visual sight from non-visual location senses (such as
//!   tremorsense): location-only detection never reveals appearance, conditions,
//!   or visual combat events.
//! - Public tokens (`obj-*`, `zone-*`) are assigned strictly within the visible
//!   set so adding, removing, or reordering hidden entities never shifts tokens.
//! - Active zone origins and casters are omitted whenever the origin cell/zone
//!   or caster is unknown/unseen.
//! - Movement reachability, paths, and AoE previews are computed strictly over
//!   the player's projected map (current visible view overlaid on historical
//!   static memory), so unseen off-screen door or edge changes cannot leak.
//! - Available actions enumerate both `actions` and `features`, reflecting turn
//!   ownership, pending reaction windows, incapacitation, action economy, and
//!   remaining resources.
//! - Projection never mutates `EncounterState` or `PlayerObservationMemory`;
//!   newly observed static snapshots and observed edge removals are returned in
//!   [`PlayerObservationDelta`] so the server can commit them explicitly.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

use serde::{Deserialize, Serialize};

use crate::content::schema::{Cover, Light, Obscurement, ZoneTag};
use crate::engine::{
    can_see, effective_light_at, is_incapacitated, locates_by_tremorsense, obscurement_at,
    parse_senses, Visibility,
};
use crate::memory::{CombatEvent, CombatEventKind, PendingContinuationState, PublicReactionNotice};
use crate::player::generic_appearance;
use crate::space::{
    area_cells, AreaShape, AreaSpecV1, CellPos, Facing, Footprint, Position, Space, SpaceView,
    SpatialPose, SpatialProfile,
};
use crate::state::{CombatantState, EncounterState, ZoneOrigin};

fn is_false(value: &bool) -> bool {
    !*value
}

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
        for removed in &delta.removed_edges {
            self.edges.remove(removed);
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_edges: Vec<(String, String)>,
}

impl PlayerObservationDelta {
    pub fn is_empty(&self) -> bool {
        self.observed_cells.is_empty()
            && self.observed_zones.is_empty()
            && self.observed_edges.is_empty()
            && self.removed_edges.is_empty()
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
    /// Shape + origin + size (+ optional facing/width) for AoE preview.
    pub aoe: Option<AoePreviewQuery>,
}

#[derive(Debug, Clone)]
pub struct AoePreviewQuery {
    pub shape: AreaShape,
    pub origin: Position,
    pub radius_ft: i32,
    pub facing: Option<Facing>,
    pub width_ft: Option<i32>,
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
    /// Present ONLY when the zone's origin cell/zone is known or its caster is
    /// visually seen; omitted when the origin is hidden behind unexplored space.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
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
    /// True when detected only via a non-visual location sense (such as
    /// tremorsense): omits appearance, conditions, and visual event access.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sensed_only: bool,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aoe_error: Option<String>,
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
    /// Separate delta of newly perceived static terrain/doors/removals for
    /// optional persistence.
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
    let mut per_observer_cells: BTreeMap<usize, BTreeSet<(i32, i32)>> = BTreeMap::new();
    let mut per_observer_zones: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut grid_dims: Option<(i32, i32)> = None;

    let mode = match state.space() {
        Some(SpaceView::Grid(grid_space)) => {
            let grid = grid_space.map();
            grid_dims = Some((grid.width, grid.height));
            for &obs in &observers {
                let mut obs_cells = BTreeSet::new();
                for y in 0..grid.height {
                    for x in 0..grid.width {
                        if can_observer_see_cell(state, &grid_space, obs, x, y) {
                            obs_cells.insert((x, y));
                            visible_cell_set.insert((x, y));
                        }
                    }
                }
                per_observer_cells.insert(obs, obs_cells);
            }
            ProjectionMode::Grid
        }
        Some(SpaceView::Zones(_)) | None => {
            if let Some(scene) = state.scene.as_deref() {
                for &obs in &observers {
                    let mut obs_zones = BTreeSet::new();
                    let obs_zone = &state.combatants[obs].zone;
                    obs_zones.insert(obs_zone.clone());
                    visible_zone_set.insert(obs_zone.clone());
                    for edge in &scene.edges {
                        let door_locked = edge.door.as_ref().is_some_and(|d| d.locked);
                        if door_locked {
                            continue;
                        }
                        let candidate = if edge.a == *obs_zone {
                            Some(&edge.b)
                        } else if !edge.one_way && edge.b == *obs_zone {
                            Some(&edge.a)
                        } else {
                            None
                        };
                        if let Some(target_zone) = candidate {
                            let target_pos = Position::Zone {
                                zone: target_zone.clone(),
                            };
                            if can_observer_see_position(state, obs, &target_pos, edge.distance) {
                                obs_zones.insert(target_zone.clone());
                                visible_zone_set.insert(target_zone.clone());
                            }
                        }
                    }
                    per_observer_zones.insert(obs, obs_zones);
                }
            }
            ProjectionMode::Zones
        }
    };

    // Distinguish visually seen combatants from tremorsense-only detections.
    // Each observer is evaluated independently for BOTH region reachability
    // (doors/walls/light/obscurement) AND target perception (`can_see`) before
    // merging, so two observers who individually cannot see a target never
    // combine to expose it.
    let mut visually_seen_indices = BTreeSet::new();
    let mut tremorsense_only_indices = BTreeSet::new();
    for (idx, c) in state.combatants.iter().enumerate() {
        if c.dormant {
            continue;
        }
        if is_controlled(c) {
            visually_seen_indices.insert(idx);
            continue;
        }
        let seen = observers.iter().any(|&obs| {
            let in_obs_region = match mode {
                ProjectionMode::Grid => c.cell().is_some_and(|[x, y]| {
                    per_observer_cells
                        .get(&obs)
                        .is_some_and(|cells| cells.contains(&(x, y)))
                }),
                ProjectionMode::Zones => per_observer_zones
                    .get(&obs)
                    .is_some_and(|zones| zones.contains(&c.zone)),
            };
            if !in_obs_region {
                return false;
            }
            let view = can_see(state, obs, idx);
            matches!(
                view.visibility,
                Visibility::Clear | Visibility::LightlyObscured
            )
        });
        if seen {
            visually_seen_indices.insert(idx);
        } else if observers
            .iter()
            .any(|&obs| locates_by_tremorsense(state, obs, idx))
        {
            tremorsense_only_indices.insert(idx);
        }
    }

    let detected_indices: BTreeSet<usize> = visually_seen_indices
        .union(&tremorsense_only_indices)
        .copied()
        .collect();

    let mut unit_counter = 0usize;
    let mut token_by_idx: BTreeMap<usize, (String, String)> = BTreeMap::new();
    let mut visual_name_by_lower: BTreeMap<String, String> = BTreeMap::new();
    let mut combatants_out = Vec::new();

    for &idx in &detected_indices {
        let c = &state.combatants[idx];
        let controlled = is_controlled(c);
        let sensed_only = tremorsense_only_indices.contains(&idx);
        unit_counter += 1;
        let (display_name, unidentified) = if controlled {
            (c.name.clone(), false)
        } else if sensed_only {
            // Tremorsense grants location only: never reveal appearance or identity.
            ("Unknown creature (tremorsense)".to_string(), true)
        } else {
            resolve_display_name(c, &identified_lower, &appearances_lower)
        };
        let token = if controlled {
            format!("pc-{unit_counter}")
        } else {
            format!("unit-{unit_counter}")
        };
        token_by_idx.insert(idx, (token.clone(), display_name.clone()));
        if !sensed_only {
            visual_name_by_lower.insert(c.name.to_ascii_lowercase(), display_name.clone());
        }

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
        // Tremorsense-only targets do not expose visual conditions.
        let conditions = if sensed_only {
            Vec::new()
        } else {
            c.conditions.iter().map(|ac| ac.condition.clone()).collect()
        };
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
            sensed_only,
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
    let mut object_token_map: BTreeMap<usize, String> = BTreeMap::new();
    let mut next_object_token = 1usize;
    let mut active_zone_token_map: BTreeMap<usize, String> = BTreeMap::new();
    let mut next_zone_token = 1usize;

    let zone_vis_ctx = ActiveZoneVisContext {
        visible_cells: &visible_cell_set,
        visible_zones: &visible_zone_set,
        visual_name_by_lower: &visual_name_by_lower,
    };

    match state.space() {
        Some(SpaceView::Grid(grid_space)) => {
            let scene = state.scene.as_deref();
            let grid = grid_space.map();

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
                        let cell_pos = Position::Cell { x, y };
                        let cell_zone = grid.zone_at(x, y);
                        let mut objects: Vec<(usize, String)> = scene
                            .map(|s| {
                                s.objects
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, obj)| {
                                        cell_zone.as_deref() == Some(obj.zone.as_str())
                                    })
                                    .map(|(oi, obj)| {
                                        (
                                            oi,
                                            obj.name
                                                .clone()
                                                .unwrap_or_else(|| "object".to_string()),
                                        )
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        objects.sort_by(|a, b| a.1.cmp(&b.1));
                        let projected_objects = objects
                            .into_iter()
                            .map(|(oi, display_name)| {
                                let token = object_token_map
                                    .entry(oi)
                                    .or_insert_with(|| {
                                        let t = format!("obj-{next_object_token}");
                                        next_object_token += 1;
                                        t
                                    })
                                    .clone();
                                ProjectedObject {
                                    token,
                                    display_name,
                                }
                            })
                            .collect();

                        let active_zones = visible_zones_at_position(
                            state,
                            &cell_pos,
                            &zone_vis_ctx,
                            &mut active_zone_token_map,
                            &mut next_zone_token,
                        );
                        let light = effective_light_at(state, &cell_pos);
                        let obscured = obscurement_at(state, &cell_pos);
                        cells_out.push(ProjectedCell {
                            x,
                            y,
                            knowledge: KnowledgeState::Visible,
                            wall: Some(wall),
                            difficult: Some(difficult),
                            cover: Some(cover),
                            elevation_ft: Some(elevation_ft),
                            light: Some(light_name(light).to_string()),
                            obscured: Some(obscurement_name(obscured).to_string()),
                            objects: projected_objects,
                            active_zones,
                        });
                    } else if let Some(prev) = input.last_observed.cells.get(&(x, y)) {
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
                        let mut objects: Vec<(usize, String)> = scene
                            .objects
                            .iter()
                            .enumerate()
                            .filter(|(_, obj)| obj.zone == zone.id)
                            .map(|(oi, obj)| {
                                (oi, obj.name.clone().unwrap_or_else(|| "object".to_string()))
                            })
                            .collect();
                        objects.sort_by(|a, b| a.1.cmp(&b.1));
                        let projected_objects = objects
                            .into_iter()
                            .map(|(oi, display_name)| {
                                let token = object_token_map
                                    .entry(oi)
                                    .or_insert_with(|| {
                                        let t = format!("obj-{next_object_token}");
                                        next_object_token += 1;
                                        t
                                    })
                                    .clone();
                                ProjectedObject {
                                    token,
                                    display_name,
                                }
                            })
                            .collect();
                        let zone_pos = Position::Zone {
                            zone: zone.id.clone(),
                        };
                        let active_zones = visible_zones_at_position(
                            state,
                            &zone_pos,
                            &zone_vis_ctx,
                            &mut active_zone_token_map,
                            &mut next_zone_token,
                        );
                        let light = effective_light_at(state, &zone_pos);
                        let obscured = obscurement_at(state, &zone_pos);
                        zones_out.push(ProjectedZone {
                            id: zone.id.clone(),
                            knowledge: KnowledgeState::Visible,
                            display_name: Some(display_name),
                            cover: Some(cover),
                            elevation_ft: Some(elevation_ft),
                            light: Some(light_name(light).to_string()),
                            obscured: Some(obscurement_name(obscured).to_string()),
                            objects: projected_objects,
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
                }

                // Preserve ExploredUnseen zones from memory even if removed off-screen.
                let emitted_zone_ids: BTreeSet<String> =
                    zones_out.iter().map(|z| z.id.clone()).collect();
                for (zone_id, prev) in &input.last_observed.zones {
                    if !emitted_zone_ids.contains(zone_id) {
                        zones_out.push(ProjectedZone {
                            id: prev.id.clone(),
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
                }

                // 1. Live edges where at least one endpoint is currently visible and
                //    both endpoints are known (visible or previously observed).
                let mut emitted_edges: BTreeSet<(String, String)> = BTreeSet::new();
                for edge in &scene.edges {
                    let a_vis = visible_zone_set.contains(&edge.a);
                    let b_vis = visible_zone_set.contains(&edge.b);
                    if !(a_vis || b_vis) {
                        continue;
                    }
                    let a_known = a_vis || input.last_observed.zones.contains_key(&edge.a);
                    let b_known = b_vis || input.last_observed.zones.contains_key(&edge.b);
                    if !a_known || !b_known {
                        continue;
                    }
                    let door_state = edge.door.as_ref().map(|d| {
                        if d.locked {
                            ProjectedDoorState::Locked
                        } else {
                            ProjectedDoorState::Open
                        }
                    });
                    let snap = ObservedEdgeSnapshot {
                        a: edge.a.clone(),
                        b: edge.b.clone(),
                        distance_ft: edge.distance,
                        difficult: edge.difficult,
                        one_way: edge.one_way,
                        door_state,
                    };
                    let key = (edge.a.clone(), edge.b.clone());
                    if input.last_observed.edges.get(&key) != Some(&snap) {
                        delta.observed_edges.push(snap);
                    }
                    emitted_edges.insert(key);
                    edges_out.push(ProjectedEdge {
                        a: edge.a.clone(),
                        b: edge.b.clone(),
                        distance_ft: edge.distance,
                        difficult: edge.difficult,
                        one_way: edge.one_way,
                        door_state,
                        knowledge: KnowledgeState::Visible,
                    });
                }

                // 2. Reconcile previously observed edges:
                //    - If at least one endpoint IS currently visible and the edge is
                //      absent from `scene.edges`, record its observed removal in
                //      `delta.removed_edges` so it won't resurrect after leaving.
                //    - If NEITHER endpoint is currently visible, serve strictly from
                //      `last_observed.edges` as `ExploredUnseen` so off-screen
                //      deletions never leak before re-observation.
                for (key, prev) in &input.last_observed.edges {
                    if emitted_edges.contains(key) {
                        continue;
                    }
                    let a_vis = visible_zone_set.contains(&prev.a);
                    let b_vis = visible_zone_set.contains(&prev.b);
                    if a_vis || b_vis {
                        delta.removed_edges.push(key.clone());
                    } else {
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

    let available_actions = compute_available_actions(state, &observers, input.pending);

    let previews = input.preview.map(|req| {
        build_previews(
            state,
            mode,
            grid_dims,
            &cells_out,
            &zones_out,
            &edges_out,
            &detected_indices,
            &token_by_idx,
            &controlled_lower,
            req,
        )
    });

    let events = project_events(input.events, &controlled_lower, &visual_name_by_lower);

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

/// Shared perception check for a position (used for both grid cells and ToTM zones).
fn can_observer_see_position(
    state: &EncounterState,
    observer: usize,
    target_pos: &Position,
    distance_ft: i32,
) -> bool {
    let obs_pos = state.combatants[observer].position_ref();
    if obs_pos.as_ref() == target_pos {
        return true;
    }
    let senses = parse_senses(state.combatants[observer].creature.senses.as_deref());
    let in_range = |r: Option<i32>| r.is_some_and(|range| range > 0 && distance_ft <= range);

    if in_range(senses.blindsight) {
        return true;
    }

    let light = effective_light_at(state, target_pos);
    let obs_heavy = obscurement_at(state, obs_pos.as_ref()) == Obscurement::Heavy;
    let target_obs = obscurement_at(state, target_pos);

    if in_range(senses.truesight) {
        let non_magical_heavy = is_non_magical_heavy_obscurement(state, obs_pos.as_ref())
            || is_non_magical_heavy_obscurement(state, target_pos);
        return !non_magical_heavy;
    }

    if obs_heavy || target_obs == Obscurement::Heavy {
        return false;
    }

    if light == Light::Dark {
        return in_range(senses.darkvision);
    }

    true
}

fn is_non_magical_heavy_obscurement(state: &EncounterState, at: &Position) -> bool {
    let Some(scene) = state.scene.as_deref() else {
        return false;
    };
    let base_heavy = if scene.mode == crate::content::schema::SceneMode::Grid {
        scene.obscured == Some(Obscurement::Heavy)
    } else {
        state
            .space()
            .and_then(|space| space.zone_of(at))
            .and_then(|id| scene.zones.iter().find(|zone| zone.id == id))
            .and_then(|zone| zone.obscured)
            .or(scene.obscured)
            == Some(Obscurement::Heavy)
    };
    if base_heavy {
        return true;
    }
    state.zones.iter().any(|zone| {
        zone.tags.contains(&ZoneTag::HeavilyObscured)
            && crate::engine::position_in_zone_with_origin(state, zone, at, 0, None, None)
                .unwrap_or(false)
    })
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
    can_observer_see_position(state, observer, &target_pos, distance)
}

fn compute_available_actions(
    state: &EncounterState,
    observers: &[usize],
    pending: Option<&PendingContinuationState>,
) -> Vec<ProjectedAction> {
    let mut actions = Vec::new();

    if let Some(cont) = pending {
        for &idx in observers {
            let c = &state.combatants[idx];
            if c.name.eq_ignore_ascii_case(&cont.window.who)
                && c.has_reaction(state.round)
                && !is_incapacitated(state, idx)
            {
                actions.push(ProjectedAction {
                    actor: c.name.clone(),
                    id: cont.window.reaction.clone(),
                    kind: "reaction".to_string(),
                });
            }
        }
        return actions;
    }

    let active_turn_idx = if state.round > 0 {
        state.initiative.get(state.turn).copied()
    } else {
        None
    };

    for &idx in observers {
        if active_turn_idx != Some(idx) {
            continue;
        }
        let c = &state.combatants[idx];
        if !c.is_active() || is_incapacitated(state, idx) {
            continue;
        }
        if crate::engine::remaining_attack_slots(state, idx) > 0 {
            if let Some(attacks) = &c.creature.attacks {
                for atk in attacks {
                    actions.push(ProjectedAction {
                        actor: c.name.clone(),
                        id: atk.id.clone(),
                        kind: "attack".to_string(),
                    });
                }
            }
        }
        // Enumerate both `actions` and `features` (matching engine resolution).
        let mut seen_abilities = BTreeSet::new();
        for entry in c
            .creature
            .actions
            .iter()
            .flatten()
            .chain(c.creature.features.iter().flatten())
        {
            let Ok(resolved) = state.content.resolve_ability(entry) else {
                continue;
            };
            let ability_id = resolved.ability.id.clone();
            if !seen_abilities.insert(ability_id.clone()) {
                continue;
            }
            let mut action_tags = resolved.ability.tags.clone();
            if resolved.ability.spell.is_some()
                && !action_tags.iter().any(|t| t.eq_ignore_ascii_case("magic"))
            {
                action_tags.push("magic".to_string());
            }
            if !crate::engine::can_spend_action_with_tags(
                state,
                idx,
                resolved.ability.activation,
                &action_tags,
            ) {
                continue;
            }
            if !crate::engine::can_afford_ability(state, idx, &resolved, entry) {
                continue;
            }
            actions.push(ProjectedAction {
                actor: c.name.clone(),
                id: ability_id,
                kind: "ability".to_string(),
            });
        }
    }

    actions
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

struct ActiveZoneVisContext<'a> {
    visible_cells: &'a BTreeSet<(i32, i32)>,
    visible_zones: &'a BTreeSet<String>,
    visual_name_by_lower: &'a BTreeMap<String, String>,
}

fn visible_zones_at_position(
    state: &EncounterState,
    pos: &Position,
    ctx: &ActiveZoneVisContext<'_>,
    zone_token_map: &mut BTreeMap<usize, String>,
    next_zone_token: &mut usize,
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
        // Only expose origin when the fixed origin position is CURRENTLY visible
        // or the caster is visually seen; static terrain memory (`ExploredUnseen`)
        // must never reveal newly created dynamic effect origins.
        let origin = match &zone.origin {
            ZoneOrigin::Caster { name } => ctx
                .visual_name_by_lower
                .get(&name.to_ascii_lowercase())
                .cloned(),
            ZoneOrigin::Fixed { position, .. } => match position {
                Position::Cell { x, y } => {
                    if ctx.visible_cells.contains(&(*x, *y)) {
                        Some(format!("({x},{y})"))
                    } else {
                        None
                    }
                }
                Position::Zone { zone: origin_zone } => {
                    if ctx.visible_zones.contains(origin_zone) {
                        Some(origin_zone.clone())
                    } else {
                        None
                    }
                }
            },
        };
        let tags = zone
            .tags
            .iter()
            .map(|t| zone_tag_name(*t).to_string())
            .collect();
        let token = zone_token_map
            .entry(idx)
            .or_insert_with(|| {
                let t = format!("zone-{}", *next_zone_token);
                *next_zone_token += 1;
                t
            })
            .clone();
        out.push(ProjectedActiveZone {
            token,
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
    grid_dims: Option<(i32, i32)>,
    projected_cells: &[ProjectedCell],
    projected_zones: &[ProjectedZone],
    projected_edges: &[ProjectedEdge],
    detected_indices: &BTreeSet<usize>,
    token_by_idx: &BTreeMap<usize, (String, String)>,
    controlled_lower: &BTreeSet<String>,
    req: &PreviewRequest,
) -> ProjectedPreviews {
    let mut reachable = Vec::new();
    let mut path = Vec::new();
    let mut aoe_affected = Vec::new();
    let mut aoe_targets = Vec::new();
    let mut aoe_error = None;

    let known_cells: BTreeMap<(i32, i32), (bool, bool)> = projected_cells
        .iter()
        .filter(|c| c.knowledge != KnowledgeState::Unexplored)
        .map(|c| {
            (
                (c.x, c.y),
                (c.wall.unwrap_or(false), c.difficult.unwrap_or(false)),
            )
        })
        .collect();

    let known_zones: BTreeSet<String> = projected_zones
        .iter()
        .filter(|z| z.knowledge != KnowledgeState::Unexplored)
        .map(|z| z.id.clone())
        .collect();

    let is_known_pos = |pos: &Position| match pos {
        Position::Cell { x, y } => known_cells.contains_key(&(*x, *y)),
        Position::Zone { zone } => known_zones.contains(zone),
    };

    if let Some(actor_name) = req.actor.as_deref() {
        if controlled_lower.contains(&actor_name.trim().to_ascii_lowercase()) {
            if let Ok(actor_idx) = state.find_index(actor_name) {
                let origin = state.combatants[actor_idx].position();
                match mode {
                    ProjectionMode::Grid => {
                        if let Position::Cell { x: ox, y: oy } = origin {
                            let GridDijkstraResult { dists, prev } =
                                dijkstra_projected_grid((ox, oy), &known_cells);
                            if let Some(budget) = req.move_budget_ft {
                                for (&(x, y), &d) in &dists {
                                    if d <= budget {
                                        reachable.push(Position::Cell { x, y });
                                    }
                                }
                            }
                            if let Some(Position::Cell { x: dx, y: dy }) = req.path_to {
                                if dists.contains_key(&(dx, dy)) {
                                    path = reconstruct_grid_path((ox, oy), (dx, dy), &prev);
                                }
                            }
                        }
                    }
                    ProjectionMode::Zones => {
                        if let Position::Zone { zone: origin_zone } = origin {
                            let (dists, prev) =
                                dijkstra_projected_zones(&origin_zone, projected_edges);
                            if let Some(budget) = req.move_budget_ft {
                                for (z, &d) in &dists {
                                    if d <= budget {
                                        reachable.push(Position::Zone { zone: z.clone() });
                                    }
                                }
                            }
                            if let Some(Position::Zone { zone: dest_zone }) = req.path_to.as_ref() {
                                if dists.contains_key(dest_zone) {
                                    path = reconstruct_zone_path(&origin_zone, dest_zone, &prev);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(aoe) = req.aoe.as_ref() {
        if !is_known_pos(&aoe.origin) {
            aoe_error = Some("AoE origin is outside known positions".to_string());
        } else {
            let profile = SpatialProfile::for_ruleset(Some(&state.content.ruleset));
            let spec = AreaSpecV1 {
                shape: aoe.shape,
                size_ft: aoe.radius_ft,
                width_ft: aoe.width_ft,
            };
            match (mode, &aoe.origin) {
                (ProjectionMode::Grid, Position::Cell { x, y }) => {
                    let pose = SpatialPose {
                        cell: CellPos { x: *x, y: *y, z: 0 },
                        footprint: Footprint::ONE,
                        facing: aoe.facing,
                    };
                    match area_cells(&spec, &pose, &profile) {
                        Ok(result) => {
                            let mut seen_xy = BTreeSet::new();
                            for cell in result.cells {
                                if let Some((w, h)) = grid_dims {
                                    if cell.x < 0 || cell.y < 0 || cell.x >= w || cell.y >= h {
                                        continue;
                                    }
                                }
                                let pos = Position::Cell {
                                    x: cell.x,
                                    y: cell.y,
                                };
                                if known_cells.contains_key(&(cell.x, cell.y))
                                    && seen_xy.insert((cell.x, cell.y))
                                {
                                    aoe_affected.push(pos);
                                }
                            }
                        }
                        Err(err) => {
                            aoe_error = Some(err.to_string());
                        }
                    }
                }
                (ProjectionMode::Zones, Position::Zone { zone: origin_zone }) => {
                    if let Err(err) = profile.validate_area(&spec) {
                        aoe_error = Some(err.to_string());
                    } else if !matches!(aoe.shape, AreaShape::Sphere | AreaShape::Emanation) {
                        aoe_error = Some(format!(
                            "area shape {:?} has no exact zone-graph representation",
                            aoe.shape
                        ));
                    } else {
                        let (dists, _) =
                            dijkstra_projected_zones_range(origin_zone, projected_edges);
                        for (z, d) in dists {
                            if aoe.shape == AreaShape::Emanation && z == *origin_zone {
                                continue;
                            }
                            if d <= aoe.radius_ft && known_zones.contains(&z) {
                                aoe_affected.push(Position::Zone { zone: z });
                            }
                        }
                    }
                }
                _ => {
                    aoe_error = Some("AoE origin mode does not match scene mode".to_string());
                }
            }

            if aoe_error.is_none() {
                for &idx in detected_indices {
                    let c_pos = state.combatants[idx].position();
                    if aoe_affected.contains(&c_pos) {
                        if let Some((token, _)) = token_by_idx.get(&idx) {
                            aoe_targets.push(token.clone());
                        }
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
        aoe_error,
    }
}

struct GridDijkstraResult {
    dists: BTreeMap<(i32, i32), i32>,
    prev: BTreeMap<(i32, i32), (i32, i32)>,
}

fn dijkstra_projected_grid(
    origin: (i32, i32),
    known_cells: &BTreeMap<(i32, i32), (bool, bool)>,
) -> GridDijkstraResult {
    let mut dists = BTreeMap::new();
    let mut prev = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    if known_cells.get(&origin).is_none_or(|&(wall, _)| wall) {
        return GridDijkstraResult { dists, prev };
    }
    dists.insert(origin, 0);
    heap.push(Reverse((0i32, origin)));

    const DIRS: [(i32, i32); 8] = [
        (1, 0),
        (-1, 0),
        (0, 1),
        (0, -1),
        (1, 1),
        (1, -1),
        (-1, 1),
        (-1, -1),
    ];

    while let Some(Reverse((cost, cur))) = heap.pop() {
        if dists.get(&cur).is_some_and(|&best| cost > best) {
            continue;
        }
        for (dx, dy) in DIRS {
            let nxt = (cur.0 + dx, cur.1 + dy);
            let Some(&(wall, difficult)) = known_cells.get(&nxt) else {
                continue;
            };
            if wall {
                continue;
            }
            if dx != 0 && dy != 0 {
                let adj1 = known_cells
                    .get(&(cur.0 + dx, cur.1))
                    .is_some_and(|&(w, _)| !w);
                let adj2 = known_cells
                    .get(&(cur.0, cur.1 + dy))
                    .is_some_and(|&(w, _)| !w);
                if !adj1 || !adj2 {
                    continue;
                }
            }
            let step = if difficult { 10 } else { 5 };
            let next_cost = cost.saturating_add(step);
            if dists.get(&nxt).is_none_or(|&best| next_cost < best) {
                dists.insert(nxt, next_cost);
                prev.insert(nxt, cur);
                heap.push(Reverse((next_cost, nxt)));
            }
        }
    }
    GridDijkstraResult { dists, prev }
}

fn reconstruct_grid_path(
    origin: (i32, i32),
    dest: (i32, i32),
    prev: &BTreeMap<(i32, i32), (i32, i32)>,
) -> Vec<Position> {
    if origin == dest {
        return Vec::new();
    }
    let mut rev = Vec::new();
    let mut cur = dest;
    while cur != origin {
        rev.push(Position::Cell { x: cur.0, y: cur.1 });
        let Some(&p) = prev.get(&cur) else {
            return Vec::new();
        };
        cur = p;
    }
    rev.reverse();
    rev
}

fn dijkstra_projected_zones(
    origin: &str,
    edges: &[ProjectedEdge],
) -> (BTreeMap<String, i32>, BTreeMap<String, String>) {
    dijkstra_projected_zones_inner(origin, edges, true)
}

fn dijkstra_projected_zones_range(
    origin: &str,
    edges: &[ProjectedEdge],
) -> (BTreeMap<String, i32>, BTreeMap<String, String>) {
    dijkstra_projected_zones_inner(origin, edges, false)
}

fn dijkstra_projected_zones_inner(
    origin: &str,
    edges: &[ProjectedEdge],
    apply_difficult: bool,
) -> (BTreeMap<String, i32>, BTreeMap<String, String>) {
    let mut dist = BTreeMap::new();
    let mut prev = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    dist.insert(origin.to_string(), 0);
    heap.push(Reverse((0i32, origin.to_string())));

    while let Some(Reverse((cost, cur))) = heap.pop() {
        if dist.get(&cur).is_some_and(|&best| cost > best) {
            continue;
        }
        for edge in edges {
            if edge.door_state == Some(ProjectedDoorState::Locked) {
                continue;
            }
            let neighbor = if edge.a == cur {
                Some(&edge.b)
            } else if !edge.one_way && edge.b == cur {
                Some(&edge.a)
            } else {
                None
            };
            let Some(nxt) = neighbor else {
                continue;
            };
            let step = if apply_difficult && edge.difficult {
                edge.distance_ft.saturating_mul(2)
            } else {
                edge.distance_ft
            };
            let next_cost = cost.saturating_add(step);
            if dist.get(nxt).is_none_or(|&best| next_cost < best) {
                dist.insert(nxt.clone(), next_cost);
                prev.insert(nxt.clone(), cur.clone());
                heap.push(Reverse((next_cost, nxt.clone())));
            }
        }
    }
    (dist, prev)
}

fn reconstruct_zone_path(
    origin: &str,
    dest: &str,
    prev: &BTreeMap<String, String>,
) -> Vec<Position> {
    if origin == dest {
        return Vec::new();
    }
    let mut rev = Vec::new();
    let mut cur = dest.to_string();
    while cur != origin {
        rev.push(Position::Zone { zone: cur.clone() });
        let Some(p) = prev.get(&cur) else {
            return Vec::new();
        };
        cur = p.clone();
    }
    rev.reverse();
    rev
}

/// Project structured events strictly field-by-field using visually authorized
/// participants, never applying global substring replacement across unseen names.
fn project_events(
    events: &[CombatEvent],
    controlled_lower: &BTreeSet<String>,
    visual_name_by_lower: &BTreeMap<String, String>,
) -> Vec<ProjectedEvent> {
    let mut out = Vec::new();

    for ev in events {
        if !ev.is_public {
            continue;
        }

        let actor_lower = ev.actor.as_deref().map(str::to_ascii_lowercase);
        let target_lower = ev.target.as_deref().map(str::to_ascii_lowercase);

        if ev.actor_only {
            let is_ctrl_actor = actor_lower
                .as_deref()
                .is_some_and(|a| controlled_lower.contains(a));
            if !is_ctrl_actor {
                continue;
            }
        }

        let actor_label = actor_lower
            .as_deref()
            .and_then(|a| visual_name_by_lower.get(a))
            .cloned();
        let target_label = target_lower
            .as_deref()
            .and_then(|t| visual_name_by_lower.get(t))
            .cloned();

        // Authorization gate:
        // - If the event has a target, the target must be controlled or visually seen.
        // - If targetless, the actor must be controlled or visually seen.
        if ev.target.is_some() {
            if target_label.is_none() {
                continue;
            }
        } else if ev.actor.is_some() && actor_label.is_none() {
            continue;
        }

        let detail = match ev.kind {
            CombatEventKind::Attack => {
                let actor = actor_label.as_deref().unwrap_or("an unseen attacker");
                let target = target_label.as_deref().unwrap_or("a target");
                format!("{actor} attacks {target}")
            }
            CombatEventKind::Cast => {
                let Some(actor) = actor_label.as_deref() else {
                    continue;
                };
                let ability = ev.ability.as_deref().unwrap_or("an ability");
                format!("{actor} casts {ability}")
            }
            CombatEventKind::Reaction => {
                let Some(actor) = actor_label.as_deref() else {
                    continue;
                };
                let reaction = ev.ability.as_deref().unwrap_or("a reaction");
                if ev.reaction_taken == Some(false) {
                    format!("{actor} declines {reaction}")
                } else {
                    format!("{actor} uses {reaction}")
                }
            }
            CombatEventKind::Damage => {
                let Some(target) = target_label.as_deref() else {
                    continue;
                };
                let target_controlled = target_lower
                    .as_deref()
                    .is_some_and(|t| controlled_lower.contains(t));
                match ev.amount {
                    Some(amount) if amount > 0 => {
                        if target_controlled {
                            match ev.temp_hp_absorbed {
                                Some(abs) if abs > 0 && abs >= amount => {
                                    format!(
                                        "{target} takes {amount} damage (absorbed by temporary HP)"
                                    )
                                }
                                Some(abs) if abs > 0 => {
                                    format!("{target} takes {amount} damage ({abs} absorbed by temporary HP)")
                                }
                                _ => format!("{target} takes {amount} damage"),
                            }
                        } else {
                            format!("{target} takes {amount} damage")
                        }
                    }
                    Some(amount) if amount < 0 => {
                        if target_controlled {
                            format!("{target} regains {} HP", -amount)
                        } else {
                            format!("{target} regains HP")
                        }
                    }
                    _ => format!("{target} takes damage"),
                }
            }
            CombatEventKind::Condition => {
                let Some(target) = target_label.as_deref() else {
                    continue;
                };
                let cond = ev.condition.as_deref().unwrap_or("a condition");
                if ev.condition_added == Some(false) {
                    format!("{target} loses {cond}")
                } else {
                    format!("{target} gains {cond}")
                }
            }
            CombatEventKind::System => continue,
        };

        let kind = match ev.kind {
            CombatEventKind::Damage if ev.amount.is_some_and(|amount| amount < 0) => {
                "heal".to_string()
            }
            _ => format!("{:?}", ev.kind).to_ascii_lowercase(),
        };

        out.push(ProjectedEvent { kind, detail });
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
