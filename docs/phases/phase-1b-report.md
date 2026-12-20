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
  - 核心类型: `CONTINUATION_SCHEMA_VERSION`（当前 `1`）、`ExecutionContext`（含可信服务端 `seed` / `nonce` / `confirm_manual` / `advantage` / `disadvantage`；随机模式下在动作启动时生成并持久化服务端私有 `seed`）、`MemoryCommand`（攻击/施法/反应应答，剔除全部文件路径、CLI `--force`、DM 覆盖开关、自授 `adv`/`dis` 及玩家骰值）、`MemoryAttackCommand`、`MemoryCastCommand`、`ReactionAnswer`、`RecordedDieRoll`、`PublicReactionNotice`、`InternalReactionWindow`、`RecordedReactionAnswer`、`PendingContinuationState`、`RejectionReason`、`ResourceDelta`、`CombatEventKind`、`CombatEvent`（含结构化 `amount` / `temp_hp_absorbed` / `condition` / `condition_added` / `reaction_taken` 字段）、`ExecutionOutcome`（`Pending` 与 `Settled` 大字段使用 `Box` 装箱）
- `crates/combat-sim/src/projection.rs`: 零文件 I/O 三态玩家视图投影
  - 入口函数: `project_player_view(input: &PlayerViewInput<'_>) -> PlayerViewOutput`
  - 核心类型: `KnowledgeState`（`Visible` / `ExploredUnseen` / `Unexplored`）、`ProjectionMode`（`Grid` / `Zones`）、`ProjectedDoorState`、`ObservedCellSnapshot`、`ObservedZoneSnapshot`、`ObservedEdgeSnapshot`、`PlayerObservationMemory`、`PlayerObservationDelta`（含 `removed_edges` 用于持久化已观察到的删边）、`PreviewRequest`、`AoePreviewQuery`（含 `shape` / `origin` / `radius_ft` / `facing` / `width_ft`）、`PlayerViewInput`、`ProjectedCell`、`ProjectedZone`、`ProjectedEdge`、`ProjectedObject`、`ProjectedActiveZone`（`origin: Option<String>` 隐藏不可见固定原点与不可见施法者）、`ProjectedCombatant`（含 `sensed_only: bool` 区分震动感知与视觉可见）、`ProjectedAction`（覆盖 `actions` 与 `features` 中可执行法术/能力）、`ProjectedPreviews`（含 `aoe_error`）、`ProjectedEvent`（按字段授权拼接，禁用全局子串替换）、`PlayerActiveTurn`、`PlayerViewOutput`
- `crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-a.yaml` & `paired-door-grid-b.yaml`: 公开部分完全相同、门后敌人/物件/描述不同的成对合成夹具，由集成测试直接解析加载，并供 Phase 2 复用
- `crates/combat-sim/tests/memory_and_projection.rs`: Phase 1B 专项集成测试（覆盖 `A1B-1`–`A1B-6` 及 PR #12 Round-1 / Round-2 全量回归，含独立 OS 沙箱子进程与读写负对照验证）

## 2. 验收矩阵

| 验收编号 | 用例或复跑命令 | 预期 | 实际值或退出码 | 证据位置 | 结论 |
| --- | --- | --- | --- | --- | --- |
| A1B-1 | `cargo test --package combat-sim --test memory_and_projection a1b_1` + `pr12_reg7_independent_subprocess_resume_and_zero_cwd_io` + `r2_reg9_sandboxed_subprocess_full_lifecycle_and_negative_control` + `cargo test --package combat-sim --test combat_ready` | 源码零文件 I/O；独立子进程在 macOS `/usr/bin/sandbox-exec` 禁止一切文件写入及对 `rules/` 与哨兵目录读取的 OS 沙箱内完成 `Attack`、`Cast`、`RespondReaction` 与 `project_player_view` 全链路，并通过读写负对照证明沙箱拦截生效；原 CLI 回归通过 | exit 0；`memory_and_projection` `22 passed; 0 failed; 2 ignored`（2 个子进程 worker 均由父测试实际调用），`combat_ready` `43 passed` | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-2 | `cargo test --package combat-sim --test memory_and_projection a1b_2` + `r2_reg8_temp_hp_full_and_partial_damage_events` | 2014 与 2024 双版飞弹分别使用/放弃护盾术：待决骰前缀为空且原输入零变更；使用后免疫飞弹并扣一次护盾资源；放弃后仅按实际伤害扣血；临时 HP 全吸收与部分吸收均正确产出总伤害与 `temp_hp_absorbed` 事件 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-3 | `cargo test --package combat-sim --test memory_and_projection a1b_3` + `pr12_reg7_independent_subprocess_resume_and_zero_cwd_io` + `r2_reg1_random_mode_persists_seed_and_rejects_tampered_or_missing_seed` | 命中后暂停并序列化续算数据，在独立子进程中反序列化恢复后原攻骰与后续骰流完全一致；随机模式动作启动即生成并持久化服务端私有 `seed`，重放必经 RNG 逐颗比对；多目标飞弹在第二窗口暂停，已答窗口不重现 | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-4 | `cargo test --package combat-sim --test memory_and_projection a1b_4` + `pr12_reg1` + `pr12_reg2` + `pr12_reg5` + `r2_reg1` + `r2_reg5` | 错窗口、重复应答、错角色、非法命令、篡改内部上下文、错误 schema 版本、随机模式缺失 `seed`、篡改未使用优势骰、骰前缀截断/追加/值篡改均返回 `Rejected`，原状态零变更；`public_message()` 脱敏；玩家命令不含 DM 覆盖开关及 `adv`/`dis` | exit 0；通过 | `crates/combat-sim/tests/memory_and_projection.rs` | 通过 |
| A1B-5 | `cargo test --package combat-sim --test memory_and_projection a1b_5` + `pr12_reg3` + `pr12_reg4` + `r2_reg2` + `r2_reg4` + `r2_reg6` | 直接加载 `paired-door-grid-{a,b}.yaml` 与成对 ToTM 场景：未开门前公开输出字节等价（含 `ActiveZone.origin` 隐藏不可见固定原点与施法者）；震动感知仅暴露位置（`sensed_only: true`、固定泛型标签、空 `conditions`）；离屏删边不泄露，亲眼观察到的删边记入 `removed_edges` 并在离开后保持删除 | exit 0；通过 | `crates/combat-sim/src/projection.rs`、`crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-{a,b}.yaml` | 通过 |
| A1B-6 | `cargo test --package combat-sim --test memory_and_projection pr12_reg1` + `pr12_reg6` + `pr12_reg7_control_switching_isolation` + `r2_reg3` + `r2_reg4` + `r2_reg7` + `r2_reg8` | 仅合并 `controlled_combatants` 视野并验证切换控制权隔离；事件投影按字段授权渲染，隐藏攻击者脱敏为 `an unseen attacker`，不受无关隐藏单位名称子串污染；震动感知不授予视觉事件权限；AoE 区分形状与朝向；`available_actions` 覆盖 `actions` 与 `features` 并按回合/反应窗/经济/资源过滤 | exit 0；通过 | `crates/combat-sim/src/projection.rs`、`crates/combat-sim/tests/memory_and_projection.rs` | 通过 |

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
  "advantage": false,
  "disadvantage": false,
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
      "is_public": true,
      "reaction_taken": true
    },
    {
      "kind": "condition",
      "actor": "Source",
      "target": "Hero",
      "ability": "magic-missile",
      "detail": "Hero gains shielded",
      "is_public": true,
      "condition": "shielded",
      "condition_added": true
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
| 原始命令与上下文 | 含 `command`、`seed`（含随机模式生成的服务端私有种子）、`nonce`、`confirm_manual`、`advantage`、`disadvantage`、`choices`、`window.context` | 不暴露（仅保留 `id`、`who`、`reaction`） |
| 骰流与重放状态 | 含 `rolls` 与 `window.rolls_used` | 不暴露 |
| 敏感信息防护 | 缺失 `seed`、前缀截断/追加/任意骰值（含未取用优势骰）篡改均返回 `DicePrefixDiverged`；篡改 `context` 返回 `ReplayMismatch`；`public_message()` 不回显内部文本 | 仅在 `who` 属于 `controlled_combatants` 时出现在 `PlayerViewOutput.pending_reaction` |

## 4. 验收与 PR #12 复核期间发现并修复的缺陷

### 初次验收与 PR #12 Round-1（8 项）
1. **ToTM 隔锁门单位可见性泄露**: 将 `visible_cell_set` / `visible_zone_set` 计算提前至 `visible_indices` 之前，要求非受控单位位于可见区域内才可被视觉识别。
2. **多目标结算事件与错误文案泄露（Round-1 #1）**: 原始引擎文本标记 `is_public: false`，公开事件按动作/反应/逐目标变化生成，`RejectionReason::public_message()` 脱敏。
3. **冻结骰前缀截断/追加/值篡改未拦截（Round-1 #2）**: 强制校验 `rolls.len() == window.rolls_used`、历史单调性，并在 `ReplayDice::new` 与 `finish_full` 逐颗比对与校验全量消耗。
4. **离屏关门/删边通过预览路径与静态快照泄露（Round-1 #3）**: `build_previews` 改为仅在玩家投影图（可见叠加 `last_observed`）上运行 Dijkstra；不可见 `ExploredUnseen` 边从 `last_observed.edges` 输出。
5. **地形/物件可见性绕过感知规则及公开 token 不稳定（Round-1 #4）**: 统一经 `can_observer_see_position` 校验光照、重度遮蔽与感官；公开 `obj-*` / `zone-*` token 按可见集合公开名排序分配。
6. **玩家命令暴露 DM 覆盖开关（Round-1 #5）**: 删除 `no_reactions`、`ignore_components`、`confirm_manual`、`no_legendary_resist`、`use_legendary_resist`，保留可信服务端 `ExecutionContext::with_confirm_manual`。
7. **AoE 忽略形状与 `available_actions` 含不可用项（Round-1 #6）**: `AoePreviewQuery` 支持 `facing` / `width_ft` 并复用 `space::area_cells`；`compute_available_actions` 按回合、反应窗、失能、经济与资源过滤。
8. **验证覆盖与 Clippy 0.1.100 告警（Round-1 #7 & #8）**: `ExecutionOutcome` 大变体装箱并消除 `type_complexity`，补齐子进程续算、共享夹具加载与控制权切换测试。

### PR #12 Round-2（9 项）
1. **随机模式仍接受篡改的冻结骰（Round-2 #1）**: `execute_command` 在 `ExecutionContext::random()`（`seed: None`）启动动作时立即生成并持久化服务端私有 `u64` 种子；`RespondReaction` 遇到缺失 `seed: None` 直接返回 `DicePrefixDiverged`（零静默降级），且所有续算强制启用 `check_against_rng = true`，篡改未取用优势骰亦可精确拦截。
2. **`ActiveZone.origin` 泄露未探索原点区域 ID 与网格坐标（Round-2 #2）**: `ProjectedActiveZone.origin` 改为 `Option<String>`，将区域本地可感知性与原点/施法者可见性分离；固定原点不在可见区域或施法者非视觉可见时省略 `origin`，门后成对 A/B 视图保持字节一致。
3. **事件泄露未见攻击者且被无关隐藏单位名称子串污染（Round-2 #3）**: 移除 `project_events` 中的全局 `mask_line` 字符串替换，改为基于 `CombatEvent` 结构化字段与视觉授权名称逐字段渲染；不可见攻击者统一脱敏为 `an unseen attacker`，隐藏旁观者命名为 `magic` 等词不再污染法术/事件文本。
4. **震动感知被当作完整视觉（Round-2 #4）**: 拆分 `visually_seen_indices` 与 `tremorsense_only_indices`，在 `ProjectedCombatant` 新增 `sensed_only: bool`；仅震动感知的单位固定输出 `Unknown creature (tremorsense)`、`unidentified: true`、空 `conditions`，且不授予事件观察或施法者原点可见权限。
5. **玩家命令仍可自授优劣势（Round-2 #5）**: 从 `MemoryAttackCommand` 与 `MemoryCastCommand` 移除 `adv`/`dis`，保留合法资源消耗（如 `use_inspiration`），将服务端权威优劣势裁定迁移至 `ExecutionContext::with_advantage` / `with_disadvantage` 并持久化于 `PendingContinuationState`。
6. **亲眼目睹的删边在离开后复活（Round-2 #6）**: 在 `PlayerObservationDelta` 新增 `removed_edges` 并在 `PlayerObservationMemory::apply` 中删除对应边；当且仅当被删边至少一端当前可见时记录移除，既防止已观测删边复活，又保留离屏删边不泄露语义。
7. **`available_actions` 漏掉 `features` 中的主动法术（Round-2 #7）**: `compute_available_actions` 合并枚举 `combatant.actions` 与 `combatant.features`（按能力 ID 去重）并统一执行激活类型、行动经济与资源余量过滤。
8. **伤害事件仅按净 `hp_delta` 计算导致临时 HP 吸收漏报（Round-2 #8）**: `build_events` 以 `(-hp_delta).max(0) + (-temp_hp_delta).max(0)` 计算总伤害，并在 `CombatEvent` 记录 `amount` 与 `temp_hp_absorbed`，完整覆盖全吸收、部分吸收与常规扣血且保持可见性门控。
9. **`A1B-1` 独立子进程文件访问证据补强（Round-2 #9）**: 新增 `r2_reg9_sandboxed_subprocess_full_lifecycle_and_negative_control`，在 macOS `/usr/bin/sandbox-exec` 沙箱中禁止一切文件写操作及对 `rules/` 和哨兵目录的读操作，覆盖 `Attack`、`Cast`、`RespondReaction` 与 `project_player_view` 全生命周期，并附带读/写负对照断言确保沙箱拦截真实生效。

## 5. 共用检查与前序回归结果

| 命令 | 退出码 | 结果摘要 |
| --- | --- | --- |
| `cargo fmt --all --check` | 0 | 通过（无格式差异） |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | 通过（`clippy 0.1.100`，0 warnings） |
| `cargo test --package combat-sim --test memory_and_projection --test combat_ready` | 0 | `memory_and_projection`: `22 passed; 0 failed; 2 ignored`（2 个子进程 worker）；`combat_ready`: `43 passed; 0 failed; 0 ignored` |
| `cargo test --workspace` | 0 | `86` 个测试套件，`1301 passed; 0 failed; 9 ignored` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check` | 0 | `0 error(s), 3 warning(s)` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check` | 0 | `0 error(s), 6 warning(s)` |
| `uv run --project tools/pdf2md pytest` | 0 | `133 passed, 7 warnings in 23.06s` |

## 6. 遗留风险与下一阶段（Phase 2）输入

- **遗留风险**: 无阻塞项。`content check` 中的 3 条（2014）与 6 条（2024）warning 均为既有规则包 `TODO` 提示，与 Phase 1B 改动无关；`cargo test --workspace` 中 9 个 `ignored` 用例包含 7 个既有基线用例与 2 个由集成测试子进程实际执行的 worker（`a1b_subprocess_resume_worker`、`a1b_sandboxed_lifecycle_worker`）。
- **交给 Phase 2 的输入**:
  - 内存执行入口 `combat_sim::memory::execute_command` 与可序列化 `PendingContinuationState`（仅服务端持久化，严禁透传至客户端）
  - 玩家投影入口 `combat_sim::projection::project_player_view` 及独立 `PlayerObservationDelta`（含 `removed_edges`）
  - 成对共享场景夹具 `crates/combat-sim/tests/fixtures/phase1b/paired-door-grid-a.yaml` 与 `paired-door-grid-b.yaml`
