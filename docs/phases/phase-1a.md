# Phase 1A · 上游融合与独立检出

[总计划 §2](../PLAN.md#L19) · [执行与取证](README.md) · [前置 0](phase-0.md) · [下一阶段 1B](phase-1b.md)

**输入**为 Phase 0 的映射、WebDND 本地适配差异及 TalkDND 提交 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`。仅同步明确列出的内容。此阶段保留 CLI 回归能力，Web 内存执行接口在 1B 抽离。

## 执行任务

1. **P1A-1 固定源树。** 用 `git -C <上游路径> rev-parse --verify '6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab^{commit}'` 核对对象。从该提交读取受跟踪文件，按下表生成新增、替换、删除、本地保留清单。避免复制上游工作区的未提交内容、个人资料和生成目录。
2. **P1A-2 同步并适配。** 先处理 workspace 依赖与共享锁，再接入引擎和数据，最后适配工具与测试。保留根发布配置与 WebDND 的目录布局。逐项记录本地差异、原因和对应测试。

| 上游源路径 | WebDND 目标 | 核对重点 |
| --- | --- | --- |
| `tools/advancement-lock/` | `crates/advancement-lock/` | 注册表、分拆的锁模块和测试，保持 CLI 可用 |
| `tools/combat-sim/` | `crates/combat-sim/` | 模块目录、测试子目录、合成夹具、引擎文档及 manifest |
| `LetsPlay/Rules/combat/` | `rules/combat/` | common、双版规则和 pack，核实后移除 2014 的 `srd-monsters.yaml` 与 `srd-spells.yaml` 冗余覆盖层 |
| `tools/talkdnd/data/classes-{2014,2024}.yaml` | `rules/chargen/` | 只同步两份职业数据，核对职业 ID 和引用 |
| `LetsPlay/tools/pdf2md/` | `tools/pdf2md/` | 定向移植 `worker.py` 的 `_normalize_ruleset` 和 `tests/test_worker.py` 对应用例，补测未知值回退 |

3. **P1A-3 排除旧仓库依赖。** 检查 `content/loader.rs` 的默认探测、manifest 相对路径、测试断言、工作目录、编译期包含和 YAML 夹具。特别检查 `forms_env.rs`、`encounter_budget.rs`、`real_content.rs`、`spell_data/main.rs`。历史说明可保留来源，执行路径必须独立。保留 `rules/defaults/` 本地裁定，核查引用。
4. **P1A-4 验证来源。** 对数据、内置常量表、测试材料逐项记录来源与版本，更新 [NOTICE](../../NOTICE) 中指向旧仓库的规则路径。来源不明的条目隔离并记录缺口，不引入上游存档、整套 CLI 或非 SRD 规则数据。
5. **P1A-5 对照测试清单。** 用 `cargo metadata --no-deps --format-version 1` 分别列出固定源树和目标中 `combat-sim` 的测试目标，再用 `cargo test --package combat-sim -- --list` 核对具体用例。追踪重命名和目录型测试，保留本地新增断言。

## 验收标准

| 编号 | 操作 | 通过条件 |
| --- | --- | --- |
| A1A-1 | 复核目录差异、依赖、来源表和发布配置 | 映射逐项有结论，退役覆盖层消失，pack 正常解析，署名路径有效；根发布配置为 `panic = "unwind"` |
| A1A-2 | 对比两个版本的内容统计与行为测试 | 2014 / 2024 结构化法术分别为 145 / 150，区分只读目录条目；六种新增怪物逐一可加载，双版 `content check` 均为 0 errors |
| A1A-3 | 跑上游对应功能测试并记录测试名 | 地图与感知、标准动作、`step-ai` / `batch` / `turn-brief`、职业特性、怪物生态、Top-15 专长、平衡评估、变形/召唤/骑乘、水下与动态光、卷轴及默认有界 Search 均有通过证据 |
| A1A-4 | 运行 `uv run --project tools/pdf2md pytest tools/pdf2md/tests/test_worker.py -k ruleset` | 命中参数化用例，数字年份及 5e / 5.5e 别名映射正确，未知值按源实现回退至 2024，完整 pytest 亦通过 |
| A1A-5 | 在无相邻上游的干净检出运行共用检查，复跑 Phase 0 校验器 | 全部成功，测试目标及用例对照无遗漏。CLI 测试不依赖私有存档，无需设置上游路径 |

**计数说明。** 固定提交的 Cargo 元数据列出 78 个集成测试目标、1 个库目标及 1 个二进制目标。保留总计划的 79 套件覆盖意图，按目标名称及实际测试逐个对照，避免混用测试文件数、目标数和用例数。

**交付**包含同步与例外清单、来源及署名、目标和用例对照、独立检出命令与结果。把仍含文件操作的调用点交给 1B。
