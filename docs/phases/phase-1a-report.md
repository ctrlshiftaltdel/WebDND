# Phase 1A 验收报告与上游融合记录

- **阶段 / 任务编号**：Phase 1A（P1A-1, P1A-2, P1A-3, P1A-4, P1A-5）
- **前置基线 / 同步来源**：Phase 0 基线 `44d1441`（`phase-0/baseline-asset-governance`）；固定上游 TalkDND 提交 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`（`v1.26.1+`，`2026-12-20 16:41:44 +0800`）
- **已验证代码候选版本**：PR #11 复核修订提交（分支 `phase-1a/upstream-sync`，基于 `origin/main` `0240dd2`；基础同步提交 `89729616b9242a96114e10f50bcd464385c1a1d8` + PR #11 审查修复）
- **验收日期**：2026-12-20
- **阶段判定**：**通过（A1A-1 至 A1A-5 全部通过，无相邻 TalkDND 的独立干净检出全部共用检查与 Phase 0 回归退出码 `0`）**

## 1. 同步与例外清单及本地适配差异（P1A-1 / P1A-2 / P1A-3）

通过 `git -C <上游> rev-parse --verify '6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab^{commit}'` 核对固定对象，仅使用 `git archive` / `git show` 从该提交读取受跟踪文件，未复制任何上游工作区未提交文件、私人存档或生成目录。

| 上游源路径（`6b2b928...`） | WebDND 目标路径 | 同步统计（新增 / 替换 / 相同 / 删除） | 适配与例外说明 |
| --- | --- | --- | --- |
| `tools/advancement-lock/` | `crates/advancement-lock/` | 11 文件（+8 / ~1 / =2 / -1） | 删除旧单文件 `src/save_lock.rs`，合入 `src/registry.rs`、`src/save_lock/*`、`src/tests.rs`；Web 执行路径不使用 SAVE 锁 |
| `tools/combat-sim/` | `crates/combat-sim/` | 267 文件（+102 / ~85 / =80 / -7） | 删除上游已重构/移除的 `.gitignore`、`src/content/schema.rs`、`tests/spell_data.rs` 及 4 份旧设计文档；保留全部模块、夹具与 78 个上游集成测试目标，新增 1 个 `chargen_sheet_options` 数据测试；移除 `engine/optional_rules.rs` 与 `content/schema/rules.rs` 中的硬编码 DMG 回退表；`cli/simulate.rs` 与 `cli.rs` 将 DMG p.249 AoE 公式与归属替换为 WebDND 原创几何 ToTM 启发式；`cli/batch.rs` 与 `cli/game.rs` 在执行第一步前拒绝子命令全局选项及外层 `--player` 下的 DM 专属 `turn-brief`；根目录 `.gitignore` 补齐 `combat-state.json` |
| `LetsPlay/Rules/combat/` | `rules/combat/` | 49 文件（+12 / ~21 / =16 / -2） | 合入 6 种双版高 CR 怪物（`aboleth`/`adult-red-dragon`/`lich`/`mage`/`troll`/`vampire`）；**移除已退役的 `rules/combat/2014/srd/srd-monsters.yaml` 与 `srd-spells.yaml`**；**剔除无法在 SRD 5.1 / 5.2.1 核验的 PHB 专长、专长辅助状态、DMG 遭遇预算表、公共 `optional_rules` 块及 3 条 DMG 辅助状态（`morale-broken`/`system-shock-shaken`/`system-shock-reeling`）** |
| `tools/talkdnd/data/classes-{2014,2024}.yaml` | `rules/chargen/` | 2 文件（~2） | 仅同步两份职业数据，未引入 `tools/talkdnd` 整包；清理 `sheet-options.yaml` 中非 SRD 战斗风格（移除 `blind-fighting`/`interception`/`thrown-weapon-fighting`/`unarmed-fighting`），校正 `dueling`/`protection` 为 `2014` SRD 5.1、`blessed-warrior`/`druidic-warrior` 为 `2024` SRD 5.2.1，并为 2024 `fighter`/`paladin`/`ranger` 显式限定各自合法的 `allowed` 战斗风格列表 |
| `LetsPlay/tools/pdf2md/` | `tools/pdf2md/` | 2 文件定向移植 | 仅移植 `pdf2md/worker.py` 的 `_normalize_ruleset` 与 `tests/test_worker.py` 参数化用例，补测未知值回退至 `2024` 并清除文件末尾多余空行 |
| （本地保留） | `Cargo.toml` | 无改动 | 保持 `[profile.release] panic = "unwind"`，未引入上游 CLI 的 `panic = "abort"` / `lto = "fat"` |
| （本地保留） | `rules/defaults/` | 无改动 | 保留 WebDND 本地桌规裁定（`rulings.md`、`rulings-2014.md`、`rulings-2024.md`） |
| （署名更新） | `NOTICE` | 1 文件更新 | 将全部规则与 `pdf2md` 路径更新为 `rules/combat/`、`rules/chargen/`、`tools/pdf2md/`，并精确标注 SRD 5.1 / 5.2.1 覆盖边界与排除项 |

### 本地路径适配与审查修复明细（P1A-3 / PR #11）

| 适配项 | 涉及文件 | 改动与原因 | 对应验证 |
| --- | --- | --- | --- |
| 默认规则库探测 | `crates/combat-sim/src/content/loader.rs` | `default_combat_library()` 优先探测 `rules/combat`，再回退 `Rules/combat`、`LetsPlay/Rules/combat` | `encounter_budget` 无 `--lib` 自动探测 `content check` |
| 夹具目录路径 | `crates/combat-sim/tests/forms_env.rs` | `tools/combat-sim/tests/fixtures/rulesets` → `crates/combat-sim/tests/fixtures/rulesets` | `forms_env`（14 passed） |
| 通用引擎原创夹具与去 DMG 回退 | `crates/combat-sim/src/engine/optional_rules.rs`、`content/schema/rules.rs`、`budget.rs`、`cli/simulate.rs`、`cli.rs`、`tests/feats_and_balance.rs`、`tests/encounter_budget.rs`、`tests/optional_rules.rs` | 移除硬编码 DMG System Shock / Spell Points 回退表与 DMG p.249 AoE 归属（改为原创几何 ToTM 启发式）；缺表巨额伤害与缺状态士气均在掷骰与消费触发前跳过且不消耗 RNG；士气失败施加状态后通过 `has_condition` 确认生效，免疫目标不误报溃逃；`budget.rs` 非整数倍率保留完整浮点精度、整数保留一位小数（如 `x1.25`、`x1.03125`、`x1.0`）；遭遇预算与可选规则测试改用完全独立的原创合成夹具并补充免疫、高精度倍率与不耗骰回归 | `feats_and_balance`（9 passed）、`encounter_budget`（7 passed）、`optional_rules`（8 passed）、`cli::simulate` 单元测通过 |
| `batch` 前置权限与全局选项拒绝 | `crates/combat-sim/src/cli/batch.rs`、`crates/combat-sim/src/cli/game.rs`、`crates/combat-sim/tests/step_ai_batch_brief.rs` | 对 `Cli` 全部 10 个全局字段穷尽解构校验，并将外层 `player` 标志传入 `parse_and_validate_batch`，在第一步执行前拒绝子命令全局选项及 `--player batch "next; turn-brief"` | `step_ai_batch_brief`（5 passed，含子命令 `--player` 与外层 `--player` 零状态变更回归） |
| 2024 职业战斗风格约束 | `rules/chargen/sheet-options.yaml`、`crates/combat-sim/tests/chargen_sheet_options.rs` | 为 2024 `fighter`/`paladin`/`ranger` 显式配置合法 `allowed` 列表，防止职业专属 `blessed-warrior`/`druidic-warrior` 跨职业开放 | `chargen_sheet_options`（1 passed） |
| 默认状态文件忽略 | `.gitignore` | 补充 `combat-state.json` 与既有 `*.state.json` 并列，避免无 `--state` 默认落盘污染工作区 | `git check-ignore -v --no-index` |
| 测试与规则夹具路径 | `crates/combat-sim/tests/fixtures/rulesets/real-{2014,2024}.yaml` 及 24 份集成测试文件 | 将 `LetsPlay/Rules/combat` 统一适配为 `rules/combat` | `cargo test --workspace` + 双版 `content check` |

> `tests/real_content.rs` 中指向旧私有存档 `LetsPlay/Saves/2026-10-19-01/combat/campaign.yaml` 的可选冒烟用例在无私有存档时自动跳过，不依赖外部存档或上游仓库。

## 2. 版权、SRD 来源与内置表核查（P1A-4）

针对 PR #11 复核意见，已对照随库受管 SRD pack（`srd-5.1-feats.pack.json`、`srd-5.2.1-feats.pack.json`、`srd-5.1-classes.pack.json`、`srd-5.2.1-classes.pack.json`、`srd-5.1-rules.pack.json`、`srd-5.2.1-rules-prose.pack.json`）逐项完成核验并清理全部无法在 SRD 5.1 / 5.2.1 中核验的版权书数据：

| 类别与路径 | SRD 核验依据（Pack / 章节） | 处理与核查结论 |
| --- | --- | --- |
| `rules/combat/2014/features.yaml` & `2014/conditions.yaml` | `srd-5.1-feats.pack.json` 仅含 `grappler`（1 项）；职业特性均核验自 `srd-5.1-classes.pack.json` | **已移除全部 15 条 PHB 2014 非 SRD 专长**及 3 条专长辅助状态（`gwm-power-attack`、`ss-power-shot`、`sentinel-halted`）；保留全部 SRD 5.1 职业特性 |
| `rules/combat/2024/features.yaml` & `2024/conditions.yaml` | `srd-5.2.1-feats.pack.json` 含 17 项专长（其中 `alert`、`savage-attacker` 在列）；`sneak-attack` 核验自 `srd-5.2.1-classes.pack.json`（`rogue-sneak-attack`） | **已移除全部 13 条 PHB 2024 非 SRD 专长**及 `sentinel-halted`；仅保留 SRD 5.2.1 已核验的 `feat-alert` 与 `feat-savage-attacker`，并将 `sneak-attack` 来源修正为 `SRD 5.2.1 Rogue L1` |
| `rules/combat/{2014,2024}/rules.yaml` & `common/{rules,conditions}.yaml` | `srd-5.1-rules.pack.json` 与 `srd-5.2.1-rules-prose.pack.json` 均不含 DMG XP 阈值/遭遇预算表、DMG 可选规则（夹击/巨额伤害/士气/法术点）及对应辅助状态 | **已移除双版 `encounter_budget` 静态表、`common/rules.yaml` 的 `optional_rules` 块及 `common/conditions.yaml` 的 `morale-broken`/`system-shock-shaken`/`system-shock-reeling`**；通用引擎能力保留，未配置时 fail-closed |
| `rules/chargen/sheet-options.yaml` | `srd-5.1-classes.pack.json`（6 项 2014 战斗风格含 `dueling`/`protection`）；`srd-5.2.1-feats.pack.json`（`archery`/`defense`/`great-weapon-fighting`/`two-weapon-fighting`）与 `srd-5.2.1-classes.pack.json`（`paladin-fighting-style` 的 `Blessed Warrior`、`ranger-fighting-style` 的 `Druidic Warrior`） | **已移除 4 条非 SRD 战斗风格**（`blind-fighting`、`interception`、`thrown-weapon-fighting`、`unarmed-fighting`）；保留的 8 条全部具备 SRD 依据（0 条 `srd: false`），且 2024 `fighter`/`paladin`/`ranger` 均显式限定各自合法 `allowed` 列表 |
| `rules/combat/common/*.yaml`、`{2014,2024}/srd/*.pack.json` | SRD 5.1 / SRD 5.2.1（CC-BY-4.0；5e-database JSON，MIT；rules-prose 源自 SRD 5.2.1） | 已登记于 `NOTICE`；2014 冗余 YAML 覆盖层已删除，pack 正常解析 |
| `rules/chargen/classes-{2014,2024}.yaml`、`weapons.yaml`、`adventures.yaml` | SRD 5.1 / SRD 5.2.1（`adventures.yaml` 仅含公开模组 slug 与起始等级事实） | 合规并已登记于 `NOTICE` |
| `rules/defaults/rulings*.md` | WebDND 本地 SRD 兼容默认裁定 | 合规保留 |
| `crates/combat-sim/src/` 与 `crates/advancement-lock/src/` | 通用规则计算引擎与数据驱动校验逻辑，已清除硬编码 DMG System Shock / Spell Points 回退表与 DMG p.249 AoE 归属（改用 WebDND 原创几何 ToTM 启发式） | 合规 |
| `crates/combat-sim/tests/` 与 `tools/pdf2md/tests/` | 原创独立合成测试夹具（无版权正文、无 DMG 数值表复用、无真实玩家存档）+ `chargen_sheet_options` 数据校验测试 | 合规 |

## 3. Cargo 目标与测试清单对照（P1A-5）

使用 `cargo metadata --no-deps --format-version 1` 对比固定源树（TalkDND `6b2b928...`）与 WebDND：

- **`combat-sim` 目标数**：上游 **80**（`lib` 1 + `bin` 1 + `test` 78） vs WebDND **81**（`lib` 1 + `bin` 1 + `test` 79；上游目标零缺失 `only_upstream = {}`，新增 WebDND 数据校验目标 `chargen_sheet_options`）。
- **`advancement-lock` 目标数**：WebDND **2**（`lib` 1 + `test/save_lock` 1）。
- **`cargo test --workspace` 总计**：85 个测试目标/文档测试套件，**1,279 passed, 0 failed, 7 ignored**（较初版新增 6 项审查回归测试，含 `batch_rejects_outer_global_flags_before_execution`、`default_srd_libraries_do_not_ship_non_srd_encounter_budget_tables`、`default_srd_libraries_omit_non_srd_optional_rules_and_unconfigured_paths_fail_closed`、`morale_condition_immunity_does_not_announce_broken_or_trigger_retreat`、`high_precision_multiplier_text_and_json_match_computed_adjusted_xp` 与 `chargen_sheet_options`）。

## 4. 环境与前置条件

- **平台 / 文件系统**：macOS（arm64 Darwin，APFS 本地卷）
- **工具链**：`cargo` / `rustc`（Rust 2021 edition workspace）、`uv` + Python 3.13.18
- **隔离检出方式**：在 `temp/phase1a-isolated-checkout` 通过 `git clone` 检出最新代码提交，确认相邻目录无 `TalkDND`（`ADJACENT_TALKDND=NO`），`unset TALKDND_ROOT COMBAT_SIM_CAMPAIGN`，验证完成后已清理临时目录。
- **规则版次**：2014（SRD 5.1）与 2024（SRD 5.2.1）

## 5. 逐项验收矩阵（A1A-1 – A1A-5）

| 验收编号 | 用例或复跑命令 | 预期 | 实际值或退出码 | 证据位置 | 结论 |
| --- | --- | --- | --- | --- | --- |
| **A1A-1** | 复核映射清单、`rules/combat/2014/srd/`、SRD 负向检查（`content show feat-lucky` / `feat-musician` / `morale-broken` / `system-shock-shaken` / `system-shock-reeling`）、`NOTICE` 及 `Cargo.toml` | 映射逐项有结论，退役覆盖层消失，非 SRD 专长、DMG 预算表与 DMG 可选规则/辅助状态不可加载，署名路径与范围准确；`panic = "unwind"` | `srd-monsters.yaml`/`srd-spells.yaml` 已删除；5 项非 SRD ID 在 2014/2024 均返回 `no content item`；`NOTICE` 与 `Cargo.toml` 核验通过（退出码 `0`） | 本报告 §1、§2；`NOTICE`；`Cargo.toml` | **通过** |
| **A1A-2** | `spell_data` 测试 + 6 怪物 `content show` + 双版 `content check` | 2014 / 2024 结构化法术为 145 / 150，区分只读 `spell_catalog`（pack 总计 319 / 339）；6 种高 CR 怪物双版均可加载；双版 `content check` 均为 0 errors | `spell_data` 18 passed；6 怪物 2014/2024 全部加载；`content check` 2014：`0 error(s), 3 warning(s)`，2024：`0 error(s), 6 warning(s)`（退出码 `0`） | `crates/combat-sim/tests/spell_data/main.rs`；本报告 §6 | **通过** |
| **A1A-3** | 运行上游对应功能与审查修复回归测试 | 地图与感知、标准动作、`step-ai`/`batch`/`turn-brief`（含子命令与外层 `--player` 零状态变更防泄露）、职业特性、怪物生态、通用专长/预算/可选规则原语、2024 战斗风格、变形/召唤/骑乘、水下与动态光、卷轴及默认有界 Search 全部通过 | `tactical_map` 7、`combat_senses` 22、`standard_actions` 3、`step_ai_batch_brief` 5、`class_features` 9、`monster_ecosystem` 6、`high_cr_monsters` 4、`feats_and_balance` 9、`encounter_budget` 7、`optional_rules` 8、`chargen_sheet_options` 1、`forms_env` 14、`spell_scrolls` 4、`ai_search` 12、`ai_tactics` 33、`structured_spells` 154（0 failed） | `cargo test --workspace` 实测日志 | **通过** |
| **A1A-4** | `uv run --project tools/pdf2md pytest tools/pdf2md/tests/test_worker.py -k ruleset -q` 与 `uv run --project tools/pdf2md pytest -q` | 命中参数化用例，数字年份与 `5e`/`5.5e` 别名映射正确，未知值回退至 `2024`，完整 pytest 通过 | ruleset 子集：`12 passed, 16 deselected`；完整 pytest：`133 passed`（退出码 `0`） | `tools/pdf2md/pdf2md/worker.py`、`tools/pdf2md/tests/test_worker.py` | **通过** |
| **A1A-5** | 在无相邻 `TalkDND` 的干净检出运行共用检查、`git diff --check`、`git check-ignore` 与 Phase 0 校验器 | 全部成功，CRLF 为 0，无空白/末尾空行告警，`combat-state.json` 命中 `.gitignore`，测试目标与用例无遗漏 | 全部命令退出码 `0`；`ADJACENT_TALKDND=NO`；`CRLF=0`；`cargo test --workspace` 85 套件 1,279 passed / 0 failed / 7 ignored；Phase 0 校验器 `ok: true` + 20 项单测通过 | 本报告 §3、§6 | **通过** |

## 6. 独立干净检出共用检查与前序回归结果

| 命令（在 `temp/phase1a-isolated-checkout`、`unset TALKDND_ROOT COMBAT_SIM_CAMPAIGN` 执行） | 退出码 | 实测结果摘要 |
| --- | --- | --- |
| `git ls-files --eol \| awk '/w\/crlf/ {n++} END {print n+0; exit (n>0)}'` | `0` | `0`（全部受管文本保持 LF） |
| `git diff --check 0240dd2..HEAD` | `0` | 无行尾空白或 EOF 空行告警 |
| `git check-ignore -v --no-index combat-state.json crates/combat-sim/combat-state.json fight.state.json` | `0` | 3 条路径均命中根目录 `.gitignore`（L11 `combat-state.json` / L10 `*.state.json`） |
| `cargo fmt --all --check` | `0` | 格式检查通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | `0` | 0 warnings, 0 errors |
| `cargo test --workspace` | `0` | 85 suites：`1279 passed, 0 failed, 7 ignored` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check` | `0` | `content check: 0 error(s), 3 warning(s)` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check` | `0` | `content check: 0 error(s), 6 warning(s)` |
| `uv run --project tools/pdf2md pytest tools/pdf2md/tests/test_worker.py -k ruleset -q` | `0` | `12 passed, 16 deselected` |
| `uv run --project tools/pdf2md pytest -q` | `0` | `133 passed` |
| `uv run --no-project python tools/asset-validator/validate_assets.py --json` | `0` | `ok: true`（334 归档、220,616,458 B、4 派生、首场景 23 项 1,953,631 B、0 errors） |
| `uv run --no-project python -m unittest discover -s tools/asset-validator -q` | `0` | `Ran 20 tests — OK` |

## 7. 交付给 Phase 1B 的文件 I/O 调用点清单与遗留说明

以下为 `crates/combat-sim/src/` 中仍执行文件读写的生产调用点，供 Phase 1B 抽离无文件 I/O 内存执行入口与三态玩家投影时精准解耦（CLI 路径继续保留）：

- **核心状态与服务写盘路径（Phase 1B 优先剥离）**：
  - `crates/combat-sim/src/service/state.rs`（L117 `EncounterState::load`、L173 待决反应 `state.save`、L203 `run_state_command_quiet` 加载、L219–245 `persist_state_party_log` 与 `write_party_state`）：加载/落盘 `EncounterState`、`PartyState`、待决反应上下文及骰点日志
  - `crates/combat-sim/src/service/combat.rs`（L199, L596, L624）、`service/context.rs`（L157, L175, L203）、`service/guards.rs`（L125, L268）、`service/status.rs`（L36, L96）
  - `crates/combat-sim/src/player.rs`（L41–45 `PlayerMask::load` 读取 `identified.yaml`；L239, L262–279 `append_combat_lines` / `append_roll` 追加 `rolls.log`）：Phase 1B 须以服务端三态投影与内存/DB 审计替代 Web 权限边界与文件日志
  - `crates/combat-sim/src/party.rs`（L509）、`encounter_lifecycle.rs`（L126, L171）、`campaign_time.rs`（L3）、`integrity.rs`（L25, L69, L98, L116, L1010）、`fsutil.rs`（L9, L68）
- **内容加载与 CLI 工具路径（保留供启动期/CLI 使用）**：
  - `crates/combat-sim/src/content/loader.rs`（22 处）、`content/full_pack.rs`（L287）、`srd.rs`、`srd_pack.rs`、`srd_prose.rs`、`playtest.rs`、`cli/{content_cmd,game,report,simulate,state_cmd}.rs`

- **未验证项**：无（A1A-1 – A1A-5 全部实测通过）。
- **遗留风险**：双版 `content check` 残留的 3 / 6 条 warning 均为上游既有 `TODO` 标注（未建模的个别法术/怪物手工条款），非错误项；Phase 1B 接入内存执行入口时须确保不触碰上述 `service/` 与 `player.rs` 写盘路径。
