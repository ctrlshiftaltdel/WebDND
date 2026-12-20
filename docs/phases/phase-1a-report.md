# Phase 1A 验收报告与上游融合记录

- **阶段 / 任务编号**：Phase 1A（P1A-1, P1A-2, P1A-3, P1A-4, P1A-5）
- **前置基线 / 同步来源**：Phase 0 基线 `44d1441`（`phase-0/baseline-asset-governance`）；固定上游 TalkDND 提交 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`（`v1.26.1+`，`2026-12-20 16:41:44 +0800`）
- **已验证代码候选版本**：`89729616b9242a96114e10f50bcd464385c1a1d8`（分支 `phase-1a/upstream-sync`）
- **验收日期**：2026-12-20
- **阶段判定**：**通过（A1A-1 至 A1A-5 全部通过，无相邻 TalkDND 的独立干净检出 9 项共用检查与 Phase 0 回归全部退出码 `0`）**

## 1. 同步与例外清单及本地适配差异（P1A-1 / P1A-2 / P1A-3）

通过 `git -C <上游> rev-parse --verify '6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab^{commit}'` 核对固定对象，仅使用 `git archive` / `git show` 从该提交读取受跟踪文件，未复制任何上游工作区未提交文件、私人存档或生成目录。

| 上游源路径（`6b2b928...`） | WebDND 目标路径 | 同步统计（新增 / 替换 / 相同 / 删除） | 适配与例外说明 |
| --- | --- | --- | --- |
| `tools/advancement-lock/` | `crates/advancement-lock/` | 11 文件（+8 / ~1 / =2 / -1） | 删除旧单文件 `src/save_lock.rs`，合入 `src/registry.rs`、`src/save_lock/*`、`src/tests.rs`；Web 执行路径不使用 SAVE 锁 |
| `tools/combat-sim/` | `crates/combat-sim/` | 266 文件（+101 / ~85 / =80 / -7） | 删除上游已重构/移除的 `.gitignore`、`src/content/schema.rs`、`tests/spell_data.rs` 及 4 份旧设计文档；保留全部模块、夹具与 78 个集成测试目标 |
| `LetsPlay/Rules/combat/` | `rules/combat/` | 49 文件（+12 / ~21 / =16 / -2） | 合入 6 种双版高 CR 怪物（`aboleth`/`adult-red-dragon`/`lich`/`mage`/`troll`/`vampire`）；**移除已退役的 `rules/combat/2014/srd/srd-monsters.yaml` 与 `srd-spells.yaml`** |
| `tools/talkdnd/data/classes-{2014,2024}.yaml` | `rules/chargen/` | 2 文件（~2） | 仅同步两份职业数据，未引入 `tools/talkdnd` 整包；保留 `adventures.yaml`、`sheet-options.yaml`、`weapons.yaml` |
| `LetsPlay/tools/pdf2md/` | `tools/pdf2md/` | 2 文件定向移植 | 仅移植 `pdf2md/worker.py` 的 `_normalize_ruleset` 与 `tests/test_worker.py` 参数化用例，并补测未知值（`unknown`、`"3.5e"`、空白）回退至 `2024` |
| （本地保留） | `Cargo.toml` | 无改动 | 保持 `[profile.release] panic = "unwind"`，未引入上游 CLI 的 `panic = "abort"` / `lto = "fat"` |
| （本地保留） | `rules/defaults/` | 无改动 | 保留 WebDND 本地桌规裁定（`rulings.md`、`rulings-2014.md`、`rulings-2024.md`） |
| （署名更新） | `NOTICE` | 1 文件更新 | 将全部规则与 `pdf2md` 路径更新为 `rules/combat/`、`rules/chargen/`、`tools/pdf2md/`，移除已退役 `2014/srd/*.yaml` 及不存在的 `AgentOrch` 条目 |

### 本地路径适配明细（P1A-3）

| 适配项 | 涉及文件 | 改动与原因 | 对应验证 |
| --- | --- | --- | --- |
| 默认规则库探测 | `crates/combat-sim/src/content/loader.rs` | `default_combat_library()` 优先探测 `rules/combat`，再回退 `Rules/combat`、`LetsPlay/Rules/combat` | `encounter_budget` 无 `--lib` 自动探测测试 |
| 夹具目录路径 | `crates/combat-sim/tests/forms_env.rs` | `tools/combat-sim/tests/fixtures/rulesets` → `crates/combat-sim/tests/fixtures/rulesets` | `forms_env`（14 passed） |
| 自动探测工作目录 | `crates/combat-sim/tests/encounter_budget.rs` | `combat_lib_root()` 指向 `../../rules/combat`；`letsplay_root()` 指向仓库根 `../..` | `encounter_budget`（5 passed） |
| 测试与规则夹具路径 | `crates/combat-sim/tests/fixtures/rulesets/real-{2014,2024}.yaml` 及 24 份集成测试文件（含 `real_content.rs`、`spell_data/main.rs`、`structured_spells/b*.rs`、`monster_ecosystem.rs`、`high_cr_monsters.rs`、`tactical_map.rs`、`standard_actions.rs` 等） | 将 `LetsPlay/Rules/combat` 统一适配为 `rules/combat`，确保对退役 `2014/srd/srd-spells.yaml` / `srd-monsters.yaml` 的缺席断言指向真实 WebDND 路径 | `cargo test --workspace` + 双版 `content check` |

> `tests/real_content.rs` 中指向旧私有存档 `LetsPlay/Saves/2026-10-19-01/combat/campaign.yaml` 的可选冒烟用例在无私有存档时自动跳过，不依赖外部存档或上游仓库。

## 2. 版权、SRD 来源与内置表核查（P1A-4）

| 类别与路径 | 规则版本 / 许可来源 | 核查结论 |
| --- | --- | --- |
| `rules/combat/common/*.yaml`、`2014/**/*.yaml`、`2024/**/*.yaml` | SRD 5.1 / SRD 5.2.1（CC-BY-4.0） | 均已登记于 `NOTICE`，无非 SRD 版权书正文或私档 |
| `rules/combat/{2014,2024}/srd/*.pack.json` | SRD 5.1 / SRD 5.2.1（5e-database JSON，MIT；rules-prose 源自 SRD 5.2.1） | 已登记于 `NOTICE`；2014 冗余 YAML 覆盖层已删除，pack 正常解析 |
| `rules/chargen/classes-{2014,2024}.yaml`、`sheet-options.yaml`、`weapons.yaml` | SRD 5.1 / SRD 5.2.1（CC-BY-4.0） | 已登记于 `NOTICE` |
| `rules/chargen/adventures.yaml` | 仅公开模组 slug 与起始等级区间事实，无书本正文 | 合规 |
| `rules/defaults/rulings*.md` | WebDND 本地 SRD 兼容默认裁定 | 合规保留 |
| `crates/combat-sim/src/` 与 `crates/advancement-lock/src/` 内置常量表 | 规则计算参数（熟练加值、施法位与规则校验常量等），全部遵循数据驱动设计（`rules.yaml` 承载遭遇预算表与法术表）；未引入宝藏表或 2024 DMG 堡垒表 | 合规，无来源不明或非 SRD 内置表 |
| `crates/combat-sim/tests/fixtures/` 与 `tools/pdf2md/tests/` | 原创合成测试夹具（无版权正文、无真实玩家存档） | 合规 |

## 3. Cargo 目标与测试清单对照（P1A-5）

使用 `cargo metadata --no-deps --format-version 1` 对比固定源树（TalkDND `6b2b928...`）与 WebDND：

- **`combat-sim` 目标数**：上游 **80**（`lib` 1 + `bin` 1 + `test` 78） vs WebDND **80**（`lib` 1 + `bin` 1 + `test` 78）；差集为空（`only_upstream = {}`，`only_webdnd = {}`），完整覆盖总计划所指 79 套件意图（78 集成测试目标 + 1 库单元目标 + 1 二进制目标）。
- **`advancement-lock` 目标数**：WebDND **2**（`lib` 1 + `test/save_lock` 1）。
- **`cargo test --package combat-sim -- --list`**：共列出 **1,200** 个具体测试用例（含目录型测试 `spell_data/main.rs` 与 `structured_spells/main.rs`）。
- **`cargo test --workspace` 总计**：84 个测试目标/文档测试套件，**1,273 passed, 0 failed, 7 ignored**。

## 4. 环境与前置条件

- **平台 / 文件系统**：macOS（arm64 Darwin，APFS 本地卷）
- **工具链**：`cargo` / `rustc`（Rust 2021 edition workspace）、`uv` + Python 3.13.18
- **隔离检出方式**：在 `temp/phase1a-isolated-checkout` 通过 `git clone` 检出提交 `89729616b9242a96114e10f50bcd464385c1a1d8`，确认相邻目录无 `TalkDND`（`ADJACENT_TALKDND=NO`），`unset TALKDND_ROOT COMBAT_SIM_CAMPAIGN`，验证完成后已清理临时目录。
- **规则版次**：2014（SRD 5.1）与 2024（SRD 5.2.1）

## 5. 逐项验收矩阵（A1A-1 – A1A-5）

| 验收编号 | 用例或复跑命令 | 预期 | 实际值或退出码 | 证据位置 | 结论 |
| --- | --- | --- | --- | --- | --- |
| **A1A-1** | 复核映射清单、`rules/combat/2014/srd/`、`NOTICE` 及 `Cargo.toml` 发布配置 | 映射逐项有结论，退役覆盖层消失，pack 正常解析，署名路径有效；`panic = "unwind"` | `srd-monsters.yaml` / `srd-spells.yaml` 已删除；`NOTICE` 路径全部对齐 `rules/` 与 `tools/pdf2md/`；`Cargo.toml` 保持 `panic = "unwind"`（退出码 `0`） | 本报告 §1、§2；`NOTICE`；`Cargo.toml` | **通过** |
| **A1A-2** | `spell_data` 测试 + 6 怪物 `content show` + 双版 `content check` | 2014 / 2024 结构化法术为 145 / 150，区分只读 `spell_catalog`（pack 总计 319 / 339）；6 种高 CR 怪物双版均可加载；双版 `content check` 均为 0 errors | `spell_data` 18 passed（断言 `EXPECTED_2014.len()==145`、`EXPECTED_2024.len()==150` 且与只读 catalog 互斥）；6 怪物 2014/2024 全部成功加载；`content check` 2014：`0 error(s), 3 warning(s)`，2024：`0 error(s), 6 warning(s)`（退出码 `0`） | `crates/combat-sim/tests/spell_data/main.rs`；本报告 §6 | **通过** |
| **A1A-3** | 运行上游对应功能集成测试并核对通过计数 | 地图与感知、标准动作、`step-ai`/`batch`/`turn-brief`、职业特性、怪物生态、Top-15 专长、平衡评估、变形/召唤/骑乘、水下与动态光、卷轴及默认有界 Search 全部通过 | `tactical_map` 7 passed、`combat_senses` 22 passed、`standard_actions` 3 passed、`step_ai_batch_brief` 4 passed、`class_features` 9 passed、`monster_ecosystem` 6 passed、`high_cr_monsters` 4 passed、`feats_and_balance` 9 passed、`encounter_budget` 5 passed、`forms_env` 14 passed、`spell_scrolls` 4 passed、`ai_search` 12 passed、`ai_tactics` 33 passed、`structured_spells` 154 passed（0 failed） | `cargo test --workspace` 实测日志 | **通过** |
| **A1A-4** | `uv run --project tools/pdf2md pytest tools/pdf2md/tests/test_worker.py -k ruleset -q` 与 `uv run --project tools/pdf2md pytest -q` | 命中参数化用例，数字年份与 `5e`/`5.5e` 别名映射正确，未知值回退至 `2024`，完整 pytest 通过 | ruleset 子集：`12 passed, 16 deselected`（含 `unknown`、`"3.5e"`、空白回退 `2024`）；完整 pytest：`133 passed`（含 `tools/pdf2md` 113 项 + `tools/asset-validator` 20 项，退出码 `0`） | `tools/pdf2md/pdf2md/worker.py`、`tools/pdf2md/tests/test_worker.py` | **通过** |
| **A1A-5** | 在无相邻 `TalkDND` 的干净检出（`89729616...`）运行共用检查与 Phase 0 校验器 | 全部成功，CRLF 为 0，测试目标与用例无遗漏，CLI 测试不依赖私有存档或上游路径 | 9 项命令全部退出码 `0`；`ADJACENT_TALKDND=NO`；`CRLF_COUNT=0`；`cargo test --workspace` 84 套件 1,273 passed / 0 failed / 7 ignored；Phase 0 校验器 `ok: true` + 20 项单测通过 | 本报告 §3、§6 | **通过** |

## 6. 独立干净检出共用检查与前序回归结果（`89729616b9242a96114e10f50bcd464385c1a1d8`）

| 命令（在 `temp/phase1a-isolated-checkout`、`unset TALKDND_ROOT COMBAT_SIM_CAMPAIGN` 执行） | 退出码 | 实测结果摘要 |
| --- | --- | --- |
| `git ls-files --eol \| grep -c 'w/crlf'` | `0` | `CRLF_COUNT=0`（全部受管文本保持 LF） |
| `cargo fmt --all --check` | `0` | 格式检查通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | `0` | 0 warnings, 0 errors |
| `cargo test --workspace` | `0` | 84 suites：`1273 passed, 0 failed, 7 ignored` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check` | `0` | `content check: 0 error(s), 3 warning(s)` |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check` | `0` | `content check: 0 error(s), 6 warning(s)` |
| `uv run --project tools/pdf2md pytest tools/pdf2md/tests/test_worker.py -k ruleset -q` | `0` | `12 passed, 16 deselected, 7 warnings in 0.14s` |
| `uv run --project tools/pdf2md pytest -q` | `0` | `133 passed, 7 warnings in 33.01s` |
| `uv run --no-project python tools/asset-validator/validate_assets.py --json` | `0` | `ok: true`（334 归档、220,616,458 B、4 派生、首场景 23 项 1,953,631 B、0 errors） |
| `uv run --no-project python -m unittest discover -s tools/asset-validator -q` | `0` | `Ran 20 tests in 0.947s — OK` |

## 7. 交付给 Phase 1B 的文件 I/O 调用点清单与遗留说明

以下为 `crates/combat-sim/src/` 中仍执行文件读写的调用点，供 Phase 1B 抽离无文件 I/O 内存执行入口与三态玩家投影时精准解耦（CLI 路径继续保留）：

- **核心状态与服务写盘路径（Phase 1B 优先剥离）**：
  - `crates/combat-sim/src/service/state.rs`（L117, L203, L243）：加载/落盘 `EncounterState`、`PartyState` 及待决反应上下文
  - `crates/combat-sim/src/service/combat.rs`（L199, L596, L624）、`service/context.rs`（L157, L175, L203）、`service/guards.rs`（L125, L268）、`service/status.rs`（L36, L96）
  - `crates/combat-sim/src/player.rs`（L469, L492）：`PlayerMask` 依赖文件读取的已知记录，Phase 1B 须以服务端三态投影替代 Web 权限边界
  - `crates/combat-sim/src/party.rs`（L509）、`encounter_lifecycle.rs`（L126, L171）、`campaign_time.rs`（L3）、`integrity.rs`（L25, L69, L98, L116, L1010）、`fsutil.rs`（L9, L68）
- **内容加载与 CLI 工具路径（保留供启动期/CLI 使用）**：
  - `crates/combat-sim/src/content/loader.rs`（22 处）、`content/full_pack.rs`（L287）、`srd.rs`、`srd_pack.rs`、`srd_prose.rs`、`playtest.rs`、`cli/{content_cmd,game,report,simulate,state_cmd}.rs`

- **未验证项**：无（A1A-1 – A1A-5 全部实测通过）。
- **遗留风险**：双版 `content check` 残留的 3 / 6 条 warning 均为上游既有 `TODO` 标注（未建模的个别法术/怪物手工条款），非错误项；Phase 1B 接入内存执行入口时须确保不触碰上述 `service/` 写盘路径。
