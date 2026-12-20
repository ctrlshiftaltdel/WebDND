# Phase 1B 验收报告：内存执行、反应重放与玩家投影

- **阶段 / 任务编号**: Phase 1B（`P1B-1`–`P1B-5`，验收 `A1B-1`–`A1B-6`）
- **分支 / 基线提交**: `phase-1b/memory-exec-and-projection`（基于 Phase 1A 提交 `69639a6`）
- **验收日期**: 2026-12-20
- **平台与环境**: macOS（本地主机工作区 `/Volumes/MacDATA/Projects/WebDND`），Rust workspace（`cargo` / `clippy 0.1.100` / `rustfmt`），Python 3.13.18（`uv run --project tools/pdf2md pytest`），规则版 `2014` 与 `2024`（SRD/合成夹具），无 HTTP / SQLite / 渲染依赖

## 1. 改动路径与下游接口

### 修改文件（最小侵入）
- `crates/combat-sim/src/lib.rs`: 导出 `pub mod memory;` 与 `pub mod projection;`
- `crates/combat-sim/src/reactions.rs`: 为 `ReactionWindow`（`context()` / `rolls_used()` / `from_parts(...)`）、`DieRoll`（`new()` / `sides()` / `value()`）、`ReplayError`（`DiceDiverged` / `WindowMismatch`）、`ReplayOutcome` 及 `ReactionReplay::finish_full` 增加 `pub(crate)` 辅助接口；在 `ReplayDice::new` 中对带种子重放逐颗校验冻结骰值，在 `finish_full` 中校验前缀未被截断或额外追加，保留既有 `finish()` 行为
- `crates/combat-sim/src/engine.rs`: 将 `position_in_zone_with_origin` 与 `is_incapacitated` 重导出为 `pub(crate)`
- `crates/combat-sim/src/engine/helpers.rs`: 将 `is_incapacitated` 可见性放宽为 `pub(crate)`
- `crates/combat-sim/src/engine/zones.rs` & `crates/combat-sim/src/engine/zones/geometry.rs`: 将 `position_in_zone_with_origin` 可见性放宽为 `pub(crate)`

### 新增文件
- `crates/combat-sim/src/memory.rs`: 零文件 I/O 内存执行入口与跨进程续算契约
  - 入口函数: `execute_command(state: &EncounterState, pending: Option<&PendingContinuationState>, command: &MemoryCommand, ctx: &ExecutionContext) -> ExecutionOutcome`
  - 核心类型: `CONTINUATION_SCHEMA_VERSION`（当前 `1`）、`ExecutionContext`（含可信服务端 `seed` / `nonce` / `confirm_manual`）、`MemoryCommand`（攻击/施法/反应应答，剔除全部文件路径、CLI `--force`、DM 覆盖开关及玩家骰值）、`MemoryAttackCommand`、`MemoryCastCommand`、`ReactionAnswer`、`RecordedDieRoll`、`PublicReactionNotice`、`InternalReactionWindow`、`RecordedReactionAnswer`、`PendingContinuationState`、`RejectionReason`、`ResourceDelta`、`CombatEventKind`、`CombatEvent`、`ExecutionOutcome`（`Pending` 与 `Settled` 大字段使用 `Box` 装箱）
- `crates/combat-sim/src/projection.rs`: 零文件 I/O 三态玩家视图投影
  - 入口函数: `project_player_view(input: &PlayerViewInput<'_>) -> PlayerViewOutput`
  - 核心类型: `KnowledgeState`（`Visible` / `ExploredUnseen` / `Unexplored`）、`ProjectionMode`（`Grid` / `Zones`）、`ProjectedDoorState`、`ObservedCellSnapshot`、`ObservedZoneSnapshot`、`ObservedEdgeSnapshot`、`PlayerObservationMemory`、`PlayerObservationDelta`、`PreviewRequest`、`AoePreviewQuery`（含 `shape` / `origin` / `radius_ft` / `facing` / `width_ft`）、`PlayerViewInput`、`ProjectedCell`、`ProjectedZone`、`ProjectedEdge`、`ProjectedObject`、`ProjectedActiveZone`、`ProjectedCombatant`、`ProjectedAction`、`ProjectedPreviews`（含 `aoe_error`）、`ProjectedEvent`、`PlayerActiveTurn`、`PlayerViewOutput`
- `crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-a.yaml` & `paired-door-grid-b.yaml`: 公开部分完全相同、门后敌人/物件/描述不同的成对合成夹具，由集成测试直接解析加载，并供 Phase 2 复用
- `crates/combat-sim/tests/memory_and_projection.rs`: Phase 1B 专项集成测试（覆盖 `A1B-1`–`A1B-6` 及 PR #12 复核回归，含独立子进程空目录恢复验证）

## 2. 验收矩阵

| 验收编号 | 用例或复跑命令 | 预期 | 实际值或退出码 | 证据位置 | 结论 |
| --- | --- | --- | --- | --- | --- |
| A1B-1 | `cargo test --package combat-sim --test memory_and_projection a1b_1` + `pr12_reg7_independent_subprocess_resume_and_zero_cwd_io` + `cargo test --package combat-sim --test combat_ready` | 源码零文件 I/O，独立子进程在空工作目录内续算不创建/修改任何文件，三类返回值（`Pending` / `Settled` / `Rejected`）均出现；原 CLI 回归通过 | exit 0；`memory_and_projection` `13 passed; 1 ignored`（被子进程测试调用的 worker），`combat_ready` `43 passed` | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-2 | `cargo test --package combat-sim --test memory_and_projection a1b_2` | 2014 与 2024 双版飞弹分别使用/放弃护盾术：待决骰前缀为空且原输入零变更；使用后免疫飞弹并扣一次护盾资源；放弃后仅按实际伤害扣血；施法者最终只扣一次 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-3 | `cargo test --package combat-sim --test memory_and_projection a1b_3` + `pr12_reg7_independent_subprocess_resume_and_zero_cwd_io` | 命中后暂停并序列化续算数据，在独立子进程中反序列化恢复后原攻骰与后续骰流完全一致；多目标飞弹在第二窗口暂停，已答窗口不重现，未答完不发布试算效果 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-4 | `cargo test --package combat-sim --test memory_and_projection a1b_4` + `pr12_reg1` + `pr12_reg2` + `pr12_reg5` | 错窗口、重复应答、错角色、非法命令、篡改内部上下文、错误 schema 版本、骰前缀截断/追加/值篡改均返回 `Rejected`，原状态零变更；`public_message()` 不泄露待决角色、反应名或底层错误链；玩家命令不含 DM 覆盖开关 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-5 | `cargo test --package combat-sim --test memory_and_projection a1b_5` + `pr12_reg3` + `pr12_reg4` | 直接加载 `paired-door-grid-{a,b}.yaml` 与成对 ToTM 场景：未开门前公开输出完全等价，开门后出现预期差异；重度遮蔽与黑暗按感知规则门控地形/物件与 delta；离屏关门或删边不通过路径/可达格或 `ExploredUnseen` 泄露；隐藏物件换序不改变公开 token | exit 0；通过 | `crates/combat-sim/src/projection.rs`、`crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-{a,b}.yaml` | 通过 |
| A1B-6 | `cargo test --package combat-sim --test memory_and_projection pr12_reg1` + `pr12_reg6` + `pr12_reg7_control_switching_isolation` | 仅合并 `controlled_combatants` 视野并验证切换控制权隔离；真实 `Settled.events` 投影不泄露敌方法术位、骰面或视线外目标伤害/拒绝反应；AoE 区分形状与朝向；`available_actions` 严格按回合、反应窗、行动经济与失能过滤 | exit 0；通过 | `crates/combat-sim/src/projection.rs`、`crates/combat-sim/tests/memory_and_projection.rs` | 通过 |

## 3. 契约样例与私有/公开字段对照（与实际序列化结构严格一致）

### 三类返回值结构样例（`ExecutionOutcome`）

- **`Pending`**（服务端持久化 `continuation`，仅向对应受控玩家下发 `notice` 与 `prompt`）：
  - `PendingContinuationState` 实际 JSON 字段：
```json
{
  "schema_version": 1,
  "command": {
    "kind": "cast",
    "who": "Source",
    "ability": "magic-missile",
    "targets": ["Hero"],
    "option": null,
    "slot": null,
    "material": null,
    "adv": false,
    "dis": false,
    "nonlethal": false,
    "exempt": [],
    "unanchored": false,
    "ring": false,
    "side": null,
    "facing": null,
    "sustain": false,
    "amount": null,
    "metamagic": null,
    "scroll": false
  },
  "seed": 21,
  "nonce": 4660,
  "confirm_manual": null,
  "choices": [],
  "rolls": [],
  "window": {
    "id": "0000000000001234-1",
    "who": "Hero",
    "reaction": "Shield",
    "context": "<server-internal-replay-context>",
    "rolls_used": 0
  }
}
```
  - `PublicReactionNotice` 实际 JSON 字段：
```json
{
  "id": "0000000000001234-1",
  "who": "Hero",
  "reaction": "Shield"
}
```

- **`Settled`**（返回 `next_state`、`resource_deltas`、`events`、`dice_rolls`）：
```json
{
  "resource_deltas": [
    {
      "combatant": "Hero",
      "hp_delta": 0,
      "temp_hp_delta": 0,
      "reaction_spent": true,
      "pools": { "spell-slot-1": -1 },
      "conditions_added": ["shielded"]
    },
    {
      "combatant": "Source",
      "hp_delta": 0,
      "temp_hp_delta": 0,
      "action_used": true,
      "reaction_spent": false,
      "pools": { "spell-slot-1": -1 }
    }
  ],
  "events": [
    {
      "kind": "cast",
      "actor": "Source",
      "ability": "magic-missile",
      "detail": "Source casts magic-missile",
      "is_public": true
    },
    {
      "kind": "reaction",
      "actor": "Hero",
      "ability": "Shield",
      "detail": "Hero uses Shield",
      "is_public": true
    },
    {
      "kind": "condition",
      "actor": "Source",
      "target": "Hero",
      "ability": "magic-missile",
      "detail": "Hero gains shielded",
      "is_public": true
    }
  ],
  "dice_rolls": [
    { "sides": 20, "value": 13 },
    { "sides": 6, "value": 3 }
  ]
}
```

- **`Rejected`**（`RejectionReason` 序列化为 `{"code": "..."}`，对外文案由 `public_message()` 脱敏输出）：
```json
{
  "code": "dice_prefix_diverged"
}
```

### 私有续算数据 vs 公开反应提示对照

| 维度 | 内部类型（`PendingContinuationState` / `InternalReactionWindow`） | 公开类型（`PublicReactionNotice`） |
| --- | --- | --- |
| 用途 | 服务端跨进程持久化与重放校验 | 下发给对应受控玩家客户端展示 |
| Schema 版本 | 含 `schema_version`（`CONTINUATION_SCHEMA_VERSION = 1`） | 不暴露 |
| 原始命令与上下文 | 含 `command`、`seed`、`nonce`、`confirm_manual`、`choices`、`window.context` | 不暴露（仅保留 `id`、`who`、`reaction`） |
| 骰流与重放状态 | 含 `rolls` 与 `window.rolls_used` | 不暴露 |
| 敏感信息防护 | 前缀截断/追加/值篡改返回 `DicePrefixDiverged`，篡改 `context` 返回 `ReplayMismatch`，`public_message()` 不回显内部文本 | 仅在 `who` 属于 `controlled_combatants` 时出现在 `PlayerViewOutput.pending_reaction` |

## 4. 验收与 PR #12 复核期间发现并修复的缺陷

1. **ToTM 隔锁门单位可见性泄露（初次验收发现）**: 将 `visible_cell_set` / `visible_zone_set` 计算提前至 `visible_indices` 之前，要求非受控单位必须位于可见区域内才能由 `can_see` 判定可见（保留 `locates_by_tremorsense` 独立感知通路）。
2. **多目标结算事件与错误文案泄露（PR #12 #1）**: 重构 `build_events`，原始引擎文本改为 `is_public: false`；公开事件改为按主动作、逐条已应答反应（`take: false` 标记 `actor_only: true`）、逐目标可见 HP/状态变化生成，不再把敌方法术位消耗、骰面或视线外目标伤害泄漏给其他玩家；`RejectionReason::public_message()` 全面脱敏。
3. **冻结骰前缀截断/追加/值篡改未拦截（PR #12 #2）**: 在 `memory.rs` 强制校验 `cont.rolls.len() == cont.window.rolls_used` 与历史 `rolls_used` 单调性；在 `reactions.rs` 的 `ReplayDice::new` 中对带种子重放逐颗比对 RNG 输出，在 `finish_full` 中校验前缀全量消耗。
4. **离屏关门/删边通过预览路径与静态快照泄露（PR #12 #3）**: `build_previews` 改为严格在玩家投影静态图（可见叠加 `last_observed`）上运行 Dijkstra（`dijkstra_projected_grid` / `dijkstra_projected_zones`）；两端均不可见的 `ExploredUnseen` ToTM 边直接从 `last_observed.edges` 输出。
5. **地形/物件可见性绕过感知规则及公开 token 不稳定（PR #12 #4）**: 网格与 ToTM 统一通过 `can_observer_see_position` 校验光照、重度遮蔽与感官；公开 `obj-*` / `zone-*` token 仅在可见实体集合内按公开名排序分配，彻底与隐藏实体数组顺序解耦。
6. **玩家命令暴露 DM 覆盖开关（PR #12 #5）**: 从 `MemoryAttackCommand` / `MemoryCastCommand` 删除 `no_reactions`、`ignore_components`、`confirm_manual`、`no_legendary_resist`、`use_legendary_resist`，仅保留可信服务端 `ExecutionContext::with_confirm_manual`。
7. **AoE 忽略形状与 `available_actions` 含不可用项（PR #12 #6）**: `AoePreviewQuery` 支持 `facing` / `width_ft` 并复用 `space::area_cells`（非法组合返回 `aoe_error`）；`compute_available_actions` 严格校验反应窗独占、当前回合、失能状态、行动/附赠行动经济、激活类型及资源池/法术位余量。
8. **验证覆盖与 Clippy 0.1.100 告警（PR #12 #7 & #8）**: `ExecutionOutcome` 大变体改为 `Box` 装箱，引入 `ReplayOutcome` 与 `GridDijkstraResult` 消除 `large_enum_variant` 与 `type_complexity`；新增独立子进程空目录续算测试、共享 YAML 夹具直接加载及控制权切换测试，并同步对齐本报告契约样例。

## 5. 共用检查与前序回归结果

| 命令 | 退出码 | 结果摘要 |
| --- | --- | --- |
| `cargo fmt --all --check` | 0 | 通过（无格式差异） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 通过（`clippy 0.1.100`，0 warnings） |
| `cargo test --package combat-sim --test memory_and_projection --test combat_ready` | 0 | `memory_and_projection`: `13 passed; 0 failed; 1 ignored`（worker）；`combat_ready`: `43 passed; 0 failed; 0 ignored` |
| `cargo test --workspace` | 0 | `86` 个测试套件，`1292 passed; 0 failed; 8 ignored` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check` | 0 | `0 error(s), 3 warning(s)` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check` | 0 | `0 error(s), 6 warning(s)` |
| `uv run --project tools/pdf2md pytest` | 0 | `133 passed, 7 warnings in 22.52s` |

## 6. 遗留风险与下一阶段（Phase 2）输入

- **遗留风险**: 无阻塞项。`content check` 中的 3 条（2014）与 6 条（2024）warning 均为既有规则包 `TODO` 提示，与 Phase 1B 改动无关；`cargo test --workspace` 中 8 个 `ignored` 用例包含 7 个既有基线用例与 1 个由 `pr12_reg7_independent_subprocess_resume_and_zero_cwd_io` 子进程实际执行的 `a1b_subprocess_resume_worker`。
- **交给 Phase 2 的输入**:
  - 内存执行入口 `combat_sim::memory::execute_command` 与可序列化 `PendingContinuationState`（仅服务端持久化，严禁透传至客户端）
  - 玩家投影入口 `combat_sim::projection::project_player_view` 及独立 `PlayerObservationDelta`
  - 成对共享场景夹具 `crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-a.yaml` 与 `paired-door-grid-b.yaml`
