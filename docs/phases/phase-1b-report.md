# Phase 1B 验收报告：内存执行、反应重放与玩家投影

- **阶段 / 任务编号**: Phase 1B（`P1B-1`–`P1B-5`，验收 `A1B-1`–`A1B-6`）
- **分支 / 基线提交**: `phase-1b/memory-exec-and-projection`（基于 Phase 1A 提交 `69639a6`）
- **验收日期**: 2026-12-20
- **平台与环境**: macOS（本地主机工作区 `/Volumes/MacDATA/Projects/WebDND`），Rust workspace（`cargo` / `clippy` / `rustfmt`），Python 3.13.18（`uv run --project tools/pdf2md pytest`），规则版 `2014` 与 `2024`（SRD/合成夹具），无 HTTP / SQLite / 渲染依赖

## 1. 改动路径与下游接口

### 修改文件（最小侵入）
- `crates/combat-sim/src/lib.rs`: 导出 `pub mod memory;` 与 `pub mod projection;`
- `crates/combat-sim/src/reactions.rs`: 为 `ReactionWindow`（`context()` / `rolls_used()` / `from_parts(...)`）、`DieRoll`（`new()` / `sides()` / `value()`）、`ReplayError`（`DiceDiverged` / `WindowMismatch`）及 `ReactionReplay::finish_full` 增加 `pub(crate)` 辅助接口，保留既有 `finish()` 行为
- `crates/combat-sim/src/engine.rs`: 将 `position_in_zone_with_origin` 重导出为 `pub(crate)`
- `crates/combat-sim/src/engine/zones.rs`: 将 `position_in_zone_with_origin` 移入 `pub(crate) use geometry::{ ... };`
- `crates/combat-sim/src/engine/zones/geometry.rs`: 将 `position_in_zone_with_origin` 可见性放宽为 `pub(crate)`

### 新增文件
- `crates/combat-sim/src/memory.rs`: 零文件 I/O 内存执行入口与跨进程续算契约
  - 入口函数: `execute_command(state: &EncounterState, continuation: Option<&PendingContinuationState>, command: &MemoryCommand, ctx: &ExecutionContext) -> ExecutionOutcome`
  - 核心类型: `CONTINUATION_SCHEMA_VERSION`（当前 `1`）、`ExecutionContext`、`MemoryCommand`（攻击/施法/反应应答，不含文件路径、CLI `force` 或玩家骰值）、`MemoryAttackCommand`、`MemoryCastCommand`、`ReactionAnswer`、`RecordedDieRoll`、`PublicReactionNotice`、`InternalReactionWindow`、`RecordedReactionAnswer`、`PendingContinuationState`、`RejectionReason`、`ResourceDelta`、`CombatEventKind`、`CombatEvent`、`ExecutionOutcome`
- `crates/combat-sim/src/projection.rs`: 零文件 I/O 三态玩家视图投影
  - 入口函数: `project_player_view(input: &PlayerViewInput<'_>) -> PlayerViewOutput`
  - 核心类型: `KnowledgeState`（`Visible` / `ExploredUnseen` / `Unexplored`）、`ProjectionMode`（`Grid` / `Zones`）、`ProjectedDoorState`、`ObservedCellSnapshot`、`ObservedZoneSnapshot`、`ObservedEdgeSnapshot`、`PlayerObservationMemory`、`PlayerObservationDelta`、`PreviewRequest`、`AoePreviewQuery`、`PlayerViewInput`、`ProjectedCell`、`ProjectedZone`、`ProjectedEdge`、`ProjectedObject`、`ProjectedActiveZone`、`ProjectedCombatant`、`ProjectedAction`、`ProjectedPreviews`、`ProjectedEvent`、`PlayerActiveTurn`、`PlayerViewOutput`
- `crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-a.yaml` & `paired-door-grid-b.yaml`: 公开部分完全相同、门后敌人/物件/光源/素材不同的成对合成夹具，供 Phase 2 直接复用
- `crates/combat-sim/tests/memory_and_projection.rs`: Phase 1B 专项集成测试（覆盖 `A1B-1`–`A1B-6`）

## 2. 验收矩阵

| 验收编号 | 用例或复跑命令 | 预期 | 实际值或退出码 | 证据位置 | 结论 |
| --- | --- | --- | --- | --- | --- |
| A1B-1 | `cargo test --package combat-sim --test memory_and_projection a1b_1` + `cargo test --package combat-sim --test combat_ready` | 无存档、锁、日志或规则文件读写，三类返回值（`Pending` / `Settled` / `Rejected`）均出现；原 CLI 回归通过 | exit 0；`memory_and_projection` `5 passed`，`combat_ready` `43 passed` | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-2 | `cargo test --package combat-sim --test memory_and_projection a1b_2` | 2014 与 2024 双版飞弹分别使用/放弃护盾术：待决骰前缀为空且原输入零变更；使用后免疫飞弹并扣一次护盾资源；放弃后仅按实际伤害扣血；施法者最终只扣一次 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-3 | `cargo test --package combat-sim --test memory_and_projection a1b_3` | 命中后暂停并序列化续算数据后恢复，原攻骰与后续骰流一致；多目标飞弹在第二窗口暂停，已答窗口不重现，未答完不发布试算效果 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-4 | `cargo test --package combat-sim --test memory_and_projection a1b_4` | 注入错窗口、重复应答、错角色、非法命令、篡改内部上下文、错误 schema 版本、骰前缀分歧时返回 `Rejected`，原状态与资源不变且无敏感错误详情泄露 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-5 | `cargo test --package combat-sim --test memory_and_projection a1b_5` | 同一玩家观察成对格网及 ToTM 场景：未开门前公开输出完全等价，开门后出现预期差异，离开后仅保留静态快照且无未知区连接或素材 ID | exit 0；通过（首次实测捕获 ToTM 隔锁门泄露缺陷，已修复后复测通过） | `crates/combat-sim/src/projection.rs`、`crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-{a,b}.yaml` | 通过 |
| A1B-6 | `cargo test --package combat-sim --test memory_and_projection a1b_5_and_a1b_6` | 不合并未授权角色视野；公开投影、路径、可达格、AoE 和事件无敌方精确资源、未识别真名、内部上下文、随机源或隐藏时钟 | exit 0；通过 | `crates/combat-sim/src/projection.rs`、`crates/combat-sim/tests/memory_and_projection.rs` | 通过 |

## 3. 契约样例与私有/公开字段对照

### 三类返回值结构样例（`ExecutionOutcome`）

- **`Pending`**: 原输入 `EncounterState` 保持不变，同时返回内部续算状态（仅服务端持久化）与公开提示（仅发送给受控角色）。
```json
{
  "outcome": "pending",
  "continuation": {
    "schema_version": 1,
    "command": { "type": "cast", "actor": "Mage", "ability": "magic-missile" },
    "window": { "window_id": "w-1", "who": "Target", "context": "<server-internal>", "rolls_used": 0 },
    "answers": [],
    "frozen_dice_prefix": []
  },
  "public_notice": {
    "window_id": "w-1",
    "who": "Target",
    "reaction_options": ["shield"]
  }
}
```
- **`Settled`**: 返回新状态副本、资源差量、结构化公开/内部事件与本次实际消耗骰值序列。
```json
{
  "outcome": "settled",
  "next_state": "<EncounterState>",
  "resource_deltas": [
    { "combatant": "Mage", "resource": "slot_1", "delta": -1 },
    { "combatant": "Target", "resource": "reaction", "delta": -1 }
  ],
  "events": [
    { "kind": "cast", "actor": "Mage", "target": "Target", "is_public": true, "detail": "..." }
  ],
  "dice_rolls": []
}
```
- **`Rejected`**: 类型化拒绝原因，原状态与资源零变更，对外消息不含内部上下文或秘密字段。
```json
{
  "outcome": "rejected",
  "reason": "dice_prefix_diverged"
}
```

### 私有续算数据 vs 公开反应提示对照

| 维度 | 内部类型（`PendingContinuationState` / `InternalReactionWindow`） | 公开类型（`PublicReactionNotice`） |
| --- | --- | --- |
| 用途 | 服务端跨进程持久化与重放校验 | 下发给对应受控玩家客户端展示 |
| Schema 版本 | 含 `schema_version`（`CONTINUATION_SCHEMA_VERSION = 1`） | 不暴露 |
| 原始命令与上下文 | 含完整 `command`、`window.context`、`answers` 历史 | 不暴露（仅保留窗口身份、目标角色及可选反应提示） |
| 骰流与重放状态 | 含 `frozen_dice_prefix` 与 `rolls_used` | 不暴露 |
| 敏感信息防护 | 篡改 `context` 或骰前缀不匹配时返回 `ReplayMismatch` / `DicePrefixDiverged`，对外消息不回显原内部文本 | 仅在目标角色属于 `controlled_combatants` 时出现在 `PlayerViewOutput.pending_reaction` |

## 4. 验收期间发现并修复的缺陷

- **缺陷**: 首次运行 `a1b_5_and_a1b_6_paired_grid_and_zones_three_state_projection` 时，在 ToTM 模式下，虽然 `vault-alpha` / `vault-beta` 与 `hall` 之间隔着锁门且未进入 `visible_zone_set`，但由于 `engine::can_see` 本身不判断 ToTM 锁门边，且 `projection.rs` 原先在计算 `visible_zone_set` 之前就计算了 `visible_indices`，导致门后未识别单位与未授权友军泄露进玩家视图。
- **修复**: 在 `crates/combat-sim/src/projection.rs` 中将 `visible_cell_set` / `visible_zone_set` 的计算提前到 `visible_indices` 之前，并要求非受控单位必须同时满足 `in_visible_region` 才能通过 `can_see` 判定为可见（保留 `locates_by_tremorsense` 作为独立感知通路）。修复后 `a1b_5_and_a1b_6` 及全量工作区测试均通过。

## 5. 共用检查与前序回归结果

| 命令 | 退出码 | 结果摘要 |
| --- | --- | --- |
| `cargo fmt --all --check` | 0 | 通过（无格式差异） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 通过（0 warnings） |
| `cargo test --workspace` | 0 | `86` 个测试套件，`1284 passed; 0 failed; 7 ignored` |
| `cargo test --package combat-sim --test combat_ready` | 0 | `43 passed; 0 failed; 0 ignored` |
| `cargo test --package combat-sim --test memory_and_projection` | 0 | `5 passed; 0 failed; 0 ignored` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check` | 0 | `0 error(s), 3 warning(s)` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check` | 0 | `0 error(s), 6 warning(s)` |
| `uv run --project tools/pdf2md pytest` | 0 | `133 passed, 7 warnings in 22.94s` |

## 6. 遗留风险与下一阶段（Phase 2）输入

- **遗留风险**: 无阻塞项。`content check` 中的 3 条（2014）与 6 条（2024）warning 均为既有规则包 `TODO` 提示，与 Phase 1B 改动无关；`cargo test --workspace` 中 7 个 `ignored` 用例为既有基线用例。
- **交给 Phase 2 的输入**:
  - 内存执行入口 `combat_sim::memory::execute_command` 与可序列化 `PendingContinuationState`（仅服务端持久化，严禁透传至客户端）
  - 玩家投影入口 `combat_sim::projection::project_player_view` 及独立 `PlayerObservationDelta`
  - 成对共享场景夹具 `crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-a.yaml` 与 `paired-door-grid-b.yaml`
