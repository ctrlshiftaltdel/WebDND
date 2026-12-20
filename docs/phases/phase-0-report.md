# Phase 0 验收报告与基线记录

- **阶段 / 任务编号**：Phase 0（P0-1, P0-2, P0-3, P0-4, P0-5）
- **基线提交 / 已复验候选版本**：基线 `dfb86a8807630dd0b5fd9cefe797a6168c3416b1`；复验提交 `44d14411302f18749fb2f6013d9c0c84269fb922`（tree `18e6f6ae6a241e13b6811ec691be6d4c6c4ba7f7`）
- **验收日期**：2026-12-20（PR #10 复审修复后复验）
- **阶段判定**：**通过（A0-1 至 A0-5 全部通过，PR #10 审查与复审意见全部闭环）**

## 1. 改动路径与可供下游调用的接口

| 路径 | 类别 | 说明 / 下游接口 |
| --- | --- | --- |
| `.gitattributes` | 新增 | 统一所有文本与 SVG 为 `text eol=lf`，PNG/WebP 等二进制显式标记为 `binary`（`-text`） |
| `.gitignore` | 修改 | 补充忽略 `temp/` 与 `.DS_Store` |
| `tools/asset-validator/validate_assets.py` | 新增 | 素材归档、用途分类、派生白名单与首场景子清单校验 CLI（规范相对路径 + realpath 去重与角色校验、PNG/WebP/SVG 真实头与尺寸/viewBox 校验、未识别/已识别双态回退链判环与防泄露、非字符串枚举安全报错） |
| `tools/asset-validator/test_validate_assets.py` | 新增 | 20 项单元测试与反例测试（覆盖单字节篡改、缺文件、重复路径、路径越界、`./`/`//`/符号链接别名绕过、非图像文件、未注册派生产物、格式/尺寸篡改、空 `purpose`、缺失 `fallback_id`、未识别回退循环、识别前延迟加载、非字符串枚举 JSON 输出与真实归档） |
| `docs/images/web-assets/asset-usage.json` | 新增 | 334 份归档素材一对一用途分类表（`master=54`, `reference=30`, `retired=67`, `runtime=183`）+ 4 份归档外派生运行时产物正向白名单（`derived_artifacts`） |
| `docs/images/web-assets/first-scene-manifest.json` | 新增 | 首场景「山间观星台 · 法师的飞弹」优化运行时子清单（23 项、总计 1,953,631 字节：首屏立即可加载 `eager=1,311,555 B`、回退按需 `on_fallback=611,072 B`、识别后按需 `on_identification=31,004 B`） |
| `docs/WEB-ASSET-PLAN.md` | 修改 | 对齐「精美 2D 界面 + 程序化 3D 舞台」，保留 2D 风格与图标，停用逐遭遇 2D 战术底图/过渡块/光栅帧动画批次 |
| `docs/images/web-assets/README.md` | 修改 | 补充 Phase 0 治理表、停用项说明、首屏派生来源与校验器复跑命令 |
| `docs/PLAN.md` | 修改 | 同步 Phase 0 换行与素材治理完成状态并链接本验收报告 |
| `docs/phases/phase-0-report.md` | 新增 | 本验收报告、独立格式变更记录与 Phase 1A 上游同步映射 |

> 注：用户原有改动 `docs/PLAN.md` 及未跟踪目录 `docs/archive/`、`docs/phases/` 均完整保留，无覆盖或丢失。

## 2. 独立格式变更记录（P0-1 / P0-2）

- **归一化前盘点（`HEAD = dfb86a8807630dd0b5fd9cefe797a6168c3416b1`）**：
  - `git status --short`：`322 M`（321 份纯 CRLF 差异 + 1 份用户实质修改 `docs/PLAN.md`），`6 ??`（`docs/archive/`、`docs/phases/` 及 4 份 macOS `.DS_Store`）。
  - `git diff --ignore-cr-at-eol --name-only`：仅 `docs/PLAN.md`。
  - `git diff --cached --name-only`：空（0 份）。
  - `git ls-files --eol`：`321 i/lf w/crlf attr/`、`206 i/-text w/-text attr/`、`91 i/lf w/lf attr/`、`42 i/none w/none attr/`（含 117 份 SVG、92 份 `.rs`、32 份 `.py`、22 份 `.yaml`、21 份 `.md`、21 份 `.json`、9 份 `.html`、3 份 `.toml`、3 份 `.css`、1 份 `.lock` 受 CRLF 影响）。
- **定向归一化动作**：
  - 未执行全树重置；仅对已辨明的 321 份 `i/lf w/crlf` 文本文件将工作区换行从 `\r\n` 转换为 `\n`，并刷新这 321 份与索引字节完全一致文件的 stat 缓存（`git diff --cached --name-only` 保持为空）。
  - 归一化前后 `git diff --ignore-cr-at-eol --name-only` 有效业务差异完全一致（除后续 Phase 0 自身新增/修改文件外，仅保留用户原改动 `docs/PLAN.md`）。
- **干净检出复核**：
  - 原隔离检出快照（`temp/phase0-isolated-checkout`）：`425 i/lf w/lf attr/text`、`206 i/-text w/-text attr/-text`、`42 i/none w/none attr/text`、`2 i/lf w/lf attr/text=auto`（共 675 份，`w/crlf = 0`）。
  - 复验提交 `44d1441`（含新增 `phase-0-report.md`）：`426 i/lf w/lf attr/text`、`206 i/-text w/-text attr/-text`、`42 i/none w/none attr/text`、`2 i/lf w/lf attr/text=auto`（共 676 份，`w/crlf = 0`）。

## 3. 环境与前置条件

- **平台 / 文件系统**：macOS（arm64 Darwin，APFS 本地卷）
- **工具链**：`cargo 1.100.1`、`rustc 1.100.1`、`uv 0.13.15`、Python `3.13.18`（`tools/pdf2md` 通过 `uv` 管理，`tools/asset-validator` 零外部依赖）
- **隔离检出方式**：将 Phase 0 候选工作树同步至项目内临时仓（`temp/phase0-stage`）并执行干净 `git clone` 至 `temp/phase0-isolated-checkout`（无相邻 `TalkDND` 目录，验证完成后已清理 `temp/`）
- **规则版次**：2014（SRD 5.1）与 2024（SRD 5.2.1）

## 4. 逐项验收矩阵（A0-1 – A0-5）

| 验收编号 | 用例或复跑命令 | 预期 | 实际值或退出码 | 证据位置 | 结论 |
| --- | --- | --- | --- | --- | --- |
| **A0-1** | 隔离干净检出后执行 `git ls-files --eol` 与 `git diff --ignore-cr-at-eol --name-only` | 受管文本全部 LF，二进制无变化，有效改动均可归因、无用户修改丢失 | 原隔离快照 `425 i/lf w/lf`（共 675 份）；提交 `44d1441` 为 `426 i/lf w/lf`、`206 i/-text w/-text`、`42 i/none w/none`、`2 i/lf w/lf attr/text=auto`（共 676 份），`w/crlf = 0`（退出码 `0`） | 本报告 §2；`.gitattributes` | **通过** |
| **A0-2** | `uv run --no-project python tools/asset-validator/validate_assets.py --json` | 334 份归档（155 PNG、156 SVG、23 WebP），合计 220,616,458 字节，零缺失、零哈希差异 | `ok: true`, `archive_count: 334 (png=155, svg=156, webp=23)`, `archive_total_bytes: 220616458`, `errors: []`（退出码 `0`） | `tools/asset-validator/validate_assets.py`、`docs/images/web-assets/manifest.json` | **通过** |
| **A0-3** | `uv run --no-project python -m unittest discover -s tools/asset-validator -v` | 单字节篡改、删文件、重复路径、越界路径、`./`/`//`/符号链接别名、非图像、未注册派生项、格式/尺寸篡改、未识别回退循环/延后加载、非字符串枚举均非零退出并指出原因 | `Ran 20 tests in 0.869s — OK`（退出码 `0`）；全部反例均返回非零退出码并输出具体错误 ID/路径与原因 | `tools/asset-validator/test_validate_assets.py` | **通过** |
| **A0-4** | 同 A0-2 联查 `asset-usage.json`（含 `derived_artifacts`）与 `first-scene-manifest.json` 及反例单测 | 334 份各有唯一用途；4 份归档外派生项经正向白名单登记并校验真实图像元数据；未识别/已识别双态回退链均无环且不依赖识别后资源 | `role_counts: master=54, reference=30, retired=67, runtime=183`、`derived_count: 4`、`first_scene_count: 23`（总计 `1,953,631 B`：`eager=1,311,555 B`、`on_fallback=611,072 B`、`on_identification=31,004 B`）（退出码 `0`） | `docs/images/web-assets/asset-usage.json`、`docs/images/web-assets/first-scene-manifest.json` | **通过** |
| **A0-5** | 在无相邻 TalkDND 的隔离检出复跑总计划 §8 全部 6 条共用检查命令，并在修复提交 `44d1441` 后复跑校验器、单测与 `pytest` | 结果可复现；记录基线测试与内容检查数据，无 Phase 0 引起的回归 | 全部 8 项命令退出码均为 `0`（详见 §5 共用检查结果） | 本报告 §5、§6 | **通过** |

## 5. 共用检查与当前基线结果（隔离检出 + `44d1441` 复验实测）

| 命令 | 退出码 | 实测结果摘要 |
| --- | --- | --- |
| `uv run --no-project python tools/asset-validator/validate_assets.py --json` | `0` | 334 份归档（220,616,458 B）、4 类用途全覆盖 + 4 份派生白名单、首场景 23 项（总 1,953,631 B；`eager=1,311,555 B`, `on_fallback=611,072 B`, `on_identification=31,004 B`），0 errors |
| `uv run --no-project python -m unittest discover -s tools/asset-validator -v` | `0` | `Ran 20 tests in 0.869s — OK` |
| `cargo fmt --all --check` | `0` | 格式检查通过（隔离检出基线，本次复验未改 Rust 代码） |
| `cargo clippy --workspace --all-targets -- -D warnings` | `0` | 0 warnings, 0 errors（隔离检出基线） |
| `cargo test --workspace` | `0` | 43 个测试目标：722 passed, 0 failed, 5 ignored（隔离检出基线，尚未合入 Phase 1A 上游新增套件） |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check` | `0` | `content check: 0 error(s), 315 warning(s)`（2014 冗余覆盖层将于 Phase 1A 移除） |
| `cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check` | `0` | `content check: 0 error(s), 27 warning(s)` |
| `uv run --project tools/pdf2md pytest` | `0` | `121 passed, 7 warnings in 20.22s`（含 `tools/pdf2md` 101 项 + `tools/asset-validator` 20 项） |

## 6. 冻结上游来源与 Phase 1A 同步映射（P0-5）

- **上游仓库**：TalkDND
- **冻结提交完整 SHA**：`6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`（`v1.26.1+`）
- **当前 WebDND 根发布配置**：`Cargo.toml` 保持 `[profile.release] panic = "unwind"`（Phase 1A 同步时严禁引入上游 CLI 的 `panic = "abort"`）

| 上游源路径（固定于 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`） | WebDND 目标路径 | 同步策略与本地适配重点 |
| --- | --- | --- |
| `tools/advancement-lock/` | `crates/advancement-lock/` | 全量同步最新拆分（`registry.rs`、`save_lock/`、`tests.rs`），供 `combat-sim` 依赖；Web 路径不使用 SAVE 锁 |
| `tools/combat-sim/` | `crates/combat-sim/` | 全量同步引擎、模块目录、测试套件、合成夹具与文档；适配 `LetsPlay/Rules/combat` → `rules/combat` 及 `tools/combat-sim/tests/fixtures`（如 `forms_env.rs`、`encounter_budget.rs`、`real_content.rs`、`spell_data/main.rs`） |
| `LetsPlay/Rules/combat/` | `rules/combat/` | 同步 `common/`、`2014/`、`2024/` 全部规则与 SRD pack；合入 6 种高 CR 怪物；删除上游已退役的 `rules/combat/2014/srd/srd-monsters.yaml` 与 `srd-spells.yaml` |
| `tools/talkdnd/data/classes-2014.yaml`、`classes-2024.yaml` | `rules/chargen/` | 仅同步两份职业数据，不整包引入 `tools/talkdnd` |
| `LetsPlay/tools/pdf2md/` | `tools/pdf2md/` | 定向移植 `worker.py` 的 `_normalize_ruleset` 与 `tests/test_worker.py` 对应用例并补测未知值回退 |
| （本地保留） | `rules/defaults/` | 保留 WebDND 本地裁定并核查引用 |
| （署名核对） | `NOTICE` | Phase 1A 同步后逐项核查数据文件与 Rust 源码内置表 SRD 边界并更新旧仓库路径 |

## 7. 未验证项、遗留风险与下一阶段所需输入

- **未验证项**：无（A0-1 – A0-5 均已实测通过）。
- **遗留风险与注意事项**：
  - 当前基线 `real-2014.yaml content check` 有 315 条 warning（因尚未合入 Phase 1A 上游最新规则与移除退役覆盖层），属于基线既有状态，非 Phase 0 引入。
  - `docs/images/web-assets/p1-first-encounter/derived/avatars/{player,enemy-mage}-128.png` 与 `p0-export/icons/spell/*-24.svg` 目前作为首场景派生运行时资产位于 `docs/images/web-assets/` 子目录，Phase 2 建立 `web/src/assets/` 时可直接引用或复制到正式构建资源目录并复用校验器。
- **交付给 Phase 1A 的输入**：
  - 统一 LF 的干净基线（`.gitattributes`）
  - 可复跑的素材校验器（`tools/asset-validator/validate_assets.py`）与 20 项自动化测试
  - 334 份归档用途表（`asset-usage.json`）与首场景 23 项运行时子清单（`first-scene-manifest.json`）
  - 冻结的上游 TalkDND 提交 SHA（`6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`）及目录映射表（本报告 §6）
