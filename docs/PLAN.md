# WebDND 设计与路线图

> WebDND 是从 TalkDND 独立拆分出来的手机竖屏优先 AI-DM D&D Web RPG 项目，独立演进与发版。
>
> **基线更新（2026-12-20）**：本版已完整融合 2026-12-20 路线图审查意见（归档见 [archive/2026-12-20-PLAN-review.md](archive/2026-12-20-PLAN-review.md)）。产品方向确立为「**精美 2D 界面 + 程序化 3D 行动/战斗舞台**」，上游同步固定到 TalkDND `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`（`v1.26.1+`），实施顺序调整为**无文件 I/O 内存执行与三态玩家投影先行，以 Phase 3A（单模型短冒险）作为首个 MVP 验收点**。原计划中的「2D 战术地图库」与「P5 二维战术地图」已被程序化 3D 行动/战斗舞台取代。

## 1. 产品方向与视觉架构（2D 界面 + 3D 战斗）

- **设备与布局优先级**：保持**手机竖屏优先**（360–430 CSS px 基线，320 px 可用宽度无横向溢出，关键触控区 ≥44×44 CSS px）。竖屏采用「上方程序化 3D 舞台（约 45–52% 视口）+ 下方 2D 叙事/快捷行动/显式反应区 + 底部抽屉式 2D 角色/物品/法术面板」；桌面与横屏渐进增强为宽屏多栏工作台（左 3D 舞台 + 右 2D 交互与侧栏面板）。
- **精美 2D 界面**：人物立绘/头像/角色卡、物品与装备背包、法术与技能栏、对话叙事与反应弹窗均采用精美 2D UI。视觉延续 [WEB-ASSET-STYLE.md](WEB-ASSET-STYLE.md)「山间观星台」写实奇幻风格（深靛蓝哑光底 `#1D263C`、蓝灰 `#52627A`、琥珀暖光 `#E5A356`、法术青 `#72DCEB`），复用 [images/web-assets/README.md](images/web-assets/README.md) 已有资产；其余 SRD 物品/法术/生物通过「分类图标 + 材质框兜底 + 重点专图按需追加」控制预生成资产规模。
- **资产分类与首屏控量**：[images/web-assets/manifest.json](images/web-assets/manifest.json) 共含 334 份图像（约 210.4 MiB），Phase 0 已通过 `.gitattributes` 统一 LF 换行并完成全部 334 份文件的大小与 SHA-256 校验，按**母版 / 参考 / 运行时 / 停用**四类落盘 [asset-usage.json](images/web-assets/asset-usage.json)，并将首场景优化运行时资源收口至 [first-scene-manifest.json](images/web-assets/first-scene-manifest.json)（验收记录见 [Phase 0 验收报告](phases/phase-0-report.md)）。
- **程序化 3D 行动/战斗舞台（减少预生成素材）**：直接消费 `crates/combat-sim` 的 3D 空间数据（5 英尺格坐标、高程 `z`/飞行高度、`terrain_volumes`、掩体、双态门、光照/遮蔽/水下标记、动态光源、6 种 AoE 与墙体几何、玩家视野战争迷雾，以及 ToTM 区域图），通过少量可复用 PBR 材质与 `InstancedMesh` 程序化生成战场，配合全程序化着色器/粒子法术特效与后端确定性点数驱动的 3D 骰子演出。
  - **镜头与可读性**：默认固定方向斜俯视镜头，允许有限旋转与缩放，确保占格、距离与目标选择始终清晰。
  - **区域模式（ToTM）**：使用分带表示相对位置，**不暗示精确格距**。
  - **降级与可控性**：动画支持跳过；**WebGL 不可用或上下文丢失时，玩家仍可通过 2D 操作正常完成回合与反应选择**。
- **单位呈现策略**：采用 **HD-2D 立体立牌棋子**（3D 阵营/占格底座、当前回合高亮与飞行高度柱 + 2D 透明立绘立牌 + 3D 移动/冲锋/受击/倒地动画），并通过 `UnitVisualAdapter` 抽象预留后续 `gltf-3d` 模型替换槽位。
- **专用 DM Harness 与模型路由**：将原本依赖通用编码 Agent 遵守的桌规纪律固化为服务端状态机、类型化工具、显式权限边界与玩家可见投影；强制 `player_choice` 与 `reaction` 永禁 `auto`。Phase 3A 先接入**单个可配置模型**完成短冒险验证，再依据实测数据在 Phase 4 扩展分层多模型路由（OpenAI 兼容 / Anthropic / Gemini）。确定性机械结算与掷骰始终由 Rust 引擎完成。

## 2. 上游 TalkDND 融合策略（固定提交 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`）

当前 WebDND 基线为 `dfb86a8`（2026-12-05）。本次上游同步**固定到 TalkDND 提交 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`（`v1.26.1+`）**，同步时记录目录映射与本地适配项；后续按需移植修复，保持 WebDND 独立发版。

- **全量同步核心资产（Phase 1A）**：
  - `crates/combat-sim/` ← `TalkDND/tools/combat-sim/`：合入 145（2014）/ 150（2024）双版结构化法术、Phase L1 战术地图与玩家战争迷雾（`engine/map.rs`）、`step-ai`/`batch`/`turn-brief`、一等标准战斗动作（`dodge`/`disengage`/`dash`/`hide`/`help`/`search`/`study`/`stand`/`prone`/`stabilize`/`potion`）、Phase L2 职业特性原语/怪物生态/Top-15 专长/`balance`、Phase L3 变形（`form`）/召唤（`summon`）/骑乘（`mount`）/水下/动态光源/卷轴施法、默认有界 `Search` AI 以及全部 79 个测试套件。
  - `crates/advancement-lock/` ← `TalkDND/tools/advancement-lock/`：同步最新模块化拆分（`registry.rs`、`save_lock/`、`tests.rs`），供 `combat-sim` 依赖（Web 执行路径不使用 SAVE 锁）。
  - `rules/combat/` ← `TalkDND/LetsPlay/Rules/combat/`：更新 `common/`、`2014/`、`2024/` 全部规则与 SRD pack，合入 6 种高 CR 怪物（`aboleth`/`adult-red-dragon`/`lich`/`mage`/`troll`/`vampire`），删除上游已退役的 2014 冗余文件 `rules/combat/2014/srd/srd-monsters.yaml` 与 `srd-spells.yaml`。
  - `rules/chargen/` ← `TalkDND/tools/talkdnd/data/`：更新 `classes-2014.yaml`、`classes-2024.yaml`。
  - `tools/pdf2md/` ← `TalkDND/LetsPlay/tools/pdf2md/`：同步 `worker.py` 的 `_normalize_ruleset` 修复与对应测试。
- **路径适配与独立检出验收**：
  - 除将 `LetsPlay/Rules/combat` 适配为 `rules/combat`（含 `content/loader.rs` 默认探测列表与测试夹具）外，还须检查并修复测试中硬编码的 `tools/combat-sim/tests/fixtures` 等路径（例如上游 `tests/forms_env.rs`）。
  - 全部验收命令必须在**没有相邻 TalkDND 仓库的干净检出**中独立跑通。
  - 根 `Cargo.toml` 始终保持 `[profile.release] panic = "unwind"`，不得引入上游 CLI 的 `panic = "abort"`。
- **非战斗领域逻辑按需抽离**：
  - 不将深度耦合旧 CLI 多文件 YAML 存档与 SAVE 锁的 `tools/talkdnd` 整包引入为过渡依赖。
  - 按阶段将纯规则/计算逻辑剥离文件 I/O 后抽离至独立 crate `crates/dnd-core`，并接入 WebDND SQLite 存储：
    - **首批（Phase 4）**：建卡与角色成长（`chargen`/`classdata`/`charsheet`）、世界时间与任务时钟（`worldtime`/`clocks`）、实体/玩家可见知识/长期记忆（`entity`/`knowledge`/`known`）、DM-only 导演与感官简报（`director`/`perception-brief`）。
    - **二批（Phase 5）**：宝藏生成（`treasure`）、荒野探索/追逐战/技能挑战（`travel`/`chase`/`challenge`）、据点/堡垒机制（`bastion`）。
- **版权与 SRD 合规核查（强制门）**：
  - 同步与抽离时必须逐项核对新增规则数据来源及 [NOTICE](../NOTICE) 署名，**核查范围同时包含数据文件与 Rust 源码中的内置表**（尤其是宝藏表、堡垒设施与事件表）。
  - **2024 DMG 堡垒系统（Bastion 设施与事件表）不属于 SRD 5.2.1**；Phase 5 引入前须完成合规审查——非 SRD 内容须改写为通用抽象/原创机制，或仅留作用户本地扩展，不得随跟踪仓库分发。

## 3. 已定存储、存档边界与事务权威

详见 [Web 事务权威 RFC（D-01–D-10）](decisions/2026-11-30-web-transaction-authority-rfc.md#L325)：

- **存档边界（无旧档包袱）**：WebDND **全部从新档开始**，当前没有需要保留的旧存档，**旧档迁移与兼容不纳入项目范围**。
  - 直接使用独立格式标识和 SQLite `schema 1` 创建战役；无需旧档探测、导入器、兼容读取、双写、文件回写、Markdown/YAML 导出或旧格式往返测试。
  - 可复用上游规则、算法与合成测试，但 Web 执行路径**不依赖** CLI 存档目录、SAVE 锁或旧版存档结构；保留已有引擎回归测试。
- **新战役可靠续玩**：
  - **唯一事务权威**：每场 Web 战役使用单个 SQLite WAL 数据库（独立格式标识与 `schema 1`），领域状态、命令回执与玩家可见结算事件同事务提交（`BEGIN IMMEDIATE ... COMMIT`）；刷新、断线、服务重启与重复提交均按 RFC D-01–D-10 验收。
  - **幂等与反应**：客户端生成并持久化 UUID v4 `command_id`，重试沿用同 ID（同 ID 不同内容拒绝）；待决反应持久化并由玩家显式确认或放弃，原骰值不重掷、资源不重复扣减。模型叙事在结算后另存并关联原命令，生成失败不阻塞或重做结算。
  - **Linux 准入与灾备**：首版仅面向 Linux 单机本地 ext4（拒绝网络盘、FUSE 与同步目录承载 WAL），**在 Phase 2 首次提供可写服务时即执行准入校验**。在线备份（`rusqlite::backup`）须核对战役身份、格式版本及 `PRAGMA integrity_check`，并**还原到独立位置后实际续玩**（运行中单拷数据库主文件不算有效快照）。
  - **进程可靠性**：服务端保持 `panic = "unwind"` 与请求级隔离，不使用 `panic = "abort"`。

## 4. 核心架构契约（Phase 1B–3A 必守边界）

### 4.1 战斗执行与持久化分离（Phase 1B）

当前 [service/state.rs](../crates/combat-sim/src/service/state.rs#L149) 在反应待决时直接写盘，完成后又[依次写入遭遇、队伍和日志](../crates/combat-sim/src/service/state.rs#L216)（上游 `6b2b928` 仍保留此路径）。直接调用会产生 SQLite 事务外的文件副作用。

Phase 1B 须由 `combat-sim` 暴露**无文件 I/O 的内存执行入口**（输入：当前状态、类型化命令、服务端执行上下文；首批覆盖攻击、施法、反应确认与放弃），返回值明确区分三类结果：

| 结果 | 引擎返回 | 服务端行为 |
| --- | --- | --- |
| **待决（`Pending`）** | 原命令、反应窗口、已回答选项、随机源上下文及已冻结骰前缀 | 同一事务保存续算所需数据及玩家提示，丢弃窗口后的试算，暂不扣费 |
| **已结算（`Settled`）** | 新状态、队伍资源变化、结构化事件与骰值记录 | 同一事务提交领域状态、命令回执与玩家可见事件 |
| **拒绝（`Rejected`）** | 类型化原因 | 保持领域状态不变，向玩家返回经裁剪的原因 |

> 随机源、内部反应上下文与完整状态**仅留在服务端**；客户端只演绎已提交且允许玩家查看的骰值。

### 4.2 三态玩家投影先于 3D 渲染（Phase 1B）

上游 `engine/map.rs` 合并多个活跃角色视野且会遍历完整场景物件与区域；[PlayerMask](../crates/combat-sim/src/player.rs#L41) 依赖文件识别记录且偏名称替换。Web 端须复用引擎感知计算，由服务端按**提交者、角色控制权及已知事实**生成统一的玩家视图：

| 玩家认知状态 | 允许下发的内容 |
| --- | --- |
| **当前可见** | 允许感知的地形、单位与动态效果；未识别单位仅使用公开外观与匿名标识 |
| **已探索但当前不可见** | 上次观察到的静态信息；隐藏其后的门状态变化与单位移动 |
| **从未探索** | 未知区域占位；省略内部物件、区域连接、光源与真实素材 ID |

HTTP 快照、命令回执、SSE 实时推送及补发事件**必须复用同一套过滤规则**；可达格、AoE 范围预览、路径提示与资源请求同样受此约束。验收须构造两份「仅在门后隐藏内容有差异」的场景，在玩家未获新感知前断言两份玩家输出完全等价。

### 4.3 身份、幂等与并发控制顺序（Phase 2）

即使 Phase 2 仅支持单人，也必须通过**最小认证**确定请求者、战役归属与可控制角色（私有部署 HTTPS、令牌轮换与运维审计留待 Phase 5）。每条变更命令携带客户端持久化的 UUID v4 `command_id` 与 `expected_revision`（反应应答另带 `reaction_id` 与显式选择），事务内严格按以下顺序执行：

1. **权限核对与幂等查重（必须先于版本校验）**：校验当前权限，按 `(campaign_id, actor_id, command_id)` 查询回执。已提交且载荷相同 → 返回原结果（按当前权限过滤）；同 ID 不同内容 → 直接拒绝。回执带格式版本，战役存续期内保留（零自动过期）。
2. **版本与资格校验**：仅对新命令校验 `expected_revision`、当前待决窗口与应答资格。两个设备用不同 `command_id` 回答同一窗口时，**只接受首次有效回答**，另一端收到拒绝与最新状态。
3. **原子提交后推送**：单事务提交领域状态、回执与玩家可见事件后再推送 SSE；重连按 `Last-Event-ID` 与当前权限补发，结果未知时允许客户端按 `command_id` 核对。

> **顺序原因**：若先校验 `expected_revision`，提交成功但响应丢失的同 ID 重试会因版本已推进而被误判为过期。

### 4.4 最小 DM Harness 约束（Phase 3A 起步，Phase 4 扩展）

延续 [DM-HARNESS-DESIGN.md](DM-HARNESS-DESIGN.md) 的六类自动化设置与「遭遇 > 场景 > 存档默认」三层优先级，并在 Phase 3A 补齐以下硬约束：

- **阶段与工具权限**：服务端按探索、社交、战斗、待决反应等阶段开放类型化工具。模型只提交意图，由 Rust 校验结算，**无权直接改写 HP、法术位、物品与世界事实**；`player_choice` 与 `reaction` 永禁 `auto`。
- **上下文与记忆隔离**：按任务注入最少必要上下文，严格区分玩家已知事实与 DM 专用信息；仅向明确配置且获准接收相应数据的端点发请求；叙事、事件与日志均须做隐私回归。
- **失败与异步重试**：**模型调用期间绝不持有 SQLite 写事务**。结算后的叙事关联原 `command_id` 另存，超时可单独重试；重复工具调用、迟到响应与供应商切换均不得重复结算或覆盖后续状态。
- **渐进式多模型**：Phase 3A 先接入**单个可配置模型**并记录延迟、调用成本、工具失败与玩家纠正次数；Phase 4 再依据实测数据拆分到 `router_fast` / `rules_strong` / `narrator` 多模型路由。

## 5. 已冻结的技术栈、目标仓库结构与待校准项

### 已冻结选型

| 层级 | 选型 | 说明 |
| --- | --- | --- |
| **服务端与持久层** | Rust Axum + Tokio + `rusqlite`（`bundled` + `backup`） | 同进程直连 `combat-sim` 与 `dnd-core`，单战役单 SQLite WAL `schema 1`，支持在线备份与 `PRAGMA integrity_check` |
| **前端与 3D 渲染** | React + TypeScript + Vite + Three.js（`@react-three/fiber` + `@react-three/drei`） | 2D UI 与 3D Canvas 无缝叠层，支持移动端触控、`InstancedMesh` 批处理与 WebGL 降级策略 |
| **AI DM 与模型路由** | 专用 DM Harness + 可配置模型路由 | Phase 3A 单模型起步；Phase 4 扩展统一 `LlmProvider`（OpenAI 兼容 / Anthropic / Gemini）分层路由 |

### 目标仓库目录拓扑

```text
WebDND/
├── Cargo.toml                  # Rust workspace（保持 panic = "unwind"）
├── .gitattributes              # 统一 LF 换行规范（Phase 0 落地）
├── crates/
│   ├── combat-sim/             # [Phase 1A/1B] TalkDND 引擎 + 无 I/O 内存执行 + 玩家感知/投影
│   ├── advancement-lock/       # [Phase 1A] 同步 TalkDND 拆分版（供 combat-sim 依赖，Web 不用 SAVE 锁）
│   ├── dnd-core/               # [Phase 4/5] 无文件 I/O 的纯非战斗领域逻辑（接入 SQLite）
│   └── web-server/             # [Phase 2/3A/4] Axum HTTP/SSE + SQLite WAL + 最小认证 + 投影 + DM Harness
├── web/                        # [Phase 2/3A/3B] React + TS + Vite + Three.js (R3F)
│   └── src/
│       ├── scene3d/            # 程序化 3D 战场、HD-2D 立牌单位、法术/弹道 VFX、3D 确定性骰子、镜头控制
│       ├── ui2d/               # 精美 2D 角色卡、背包装备、法术技能栏、反应面板、叙事流、断线核对条
│       └── assets/             # 稳定 ID 资产清单（仅运行时优化资源 + 分类兜底 + 3D 程序化材质）
├── rules/                      # [Phase 1A] 同步 TalkDND combat(common/2014/2024) + chargen + defaults
├── tools/pdf2md/               # [Phase 1A] 同步 TalkDND ruleset 归一化修复
└── docs/                       # 架构规划、审查归档、2D 视觉规范、既有素材库与 P0 原型
```

### 移动端性能与体验初始目标（待 Phase 2 真机实测校准，尚未冻结）

Phase 2 起须在 iOS Safari 与 Android Chrome 建立测量基线，实测时记录设备型号、浏览器版本、场景规模与画质档位。以下为**待验证初值**：

| 指标 | 初始目标（待校准） |
| --- | --- |
| 普通战斗帧率 | 稳定达到 30 FPS，高性能设备争取 60 FPS |
| 首场景冷启动压缩传输量 | ≤ 5 MB |
| 常规场景每帧绘制调用 | ≤ 100 次 |
| DPR（设备像素比） | 低耗档 1–1.25，普通档上限 2 |
| 点击至本地视觉反馈 | ≤ 100 ms |
| 静止场景渲染 | 按需渲染，持续记录内存与发热 |

同时继续执行 **320 / 360 / 390 / 430 CSS px** 四档布局检查与 **≥44×44 CSS px** 关键触控区要求；真机额外覆盖软键盘、短视口、切后台与 WebGL 上下文丢失。护盾术选择始终可见、无预选，并保留断线核对入口。

### 仍待细化的运营与交互项

1. **私有部署加固**：HTTPS 反向代理基线、令牌轮换与运维审计方案（Phase 5 落地，最小认证前置至 Phase 2）。
2. **行动建议数量**：每幕建议行动的默认条数区间（参考 CLI 2–4 条，始终保留自由输入）。
3. **真机指标冻结**：基于 Phase 2–3A 实测数据校准并冻结上表移动端性能阈值。

## 6. 分阶段实施路线（Phase 0 – Phase 5，Phase 3A 为首个 MVP）

Agent 执行前请先读 [共用执行与验收指南](phases/README.md)，再点击下表阶段名查看前置输入、任务、逐项验收标准和交付证据。阶段文档细化本计划，表中完成标志均为待验证目标。

| 阶段与执行方案 | 主要工作 | 完成标志 |
| --- | --- | --- |
| **[Phase 0](phases/phase-0.md)**<br>基线与素材治理 | 统一 LF（`.gitattributes`）、冻结上游 TalkDND 提交 SHA、校验 334 份图像（156 份 SVG 中曾有 115 份受 CRLF 影响）大小与 SHA-256、按「母版/参考/运行时/停用」分类；同步修订 [WEB-ASSET-PLAN.md](WEB-ASSET-PLAN.md) | 干净检出后能复现基线并校验素材；首场景运行时资源清单与母版/预览明确分离 |
| **[Phase 1A](phases/phase-1a.md)**<br>上游融合与路径适配 | 同步 `combat-sim`、`advancement-lock`、`rules/`、`tools/pdf2md`（固定 `6b2b928fcc9c3016a88da8c8e746d10e4ea3ddab`）；清理退役的 2014 冗余文件；修复 `LetsPlay/Rules/combat` 与 `tools/combat-sim/tests/fixtures`（如 `forms_env.rs`）路径；核查 SRD 边界与 `NOTICE`；保持 `panic = "unwind"` | **无相邻 TalkDND 仓库的独立检出**即可通过 Rust fmt/clippy/test、双版 `content check`（0 errors）与 `pdf2md` pytest |
| **[Phase 1B](phases/phase-1b.md)**<br>内存执行与投影契约 | 抽离无文件 I/O 的战斗执行入口（`Pending` / `Settled` / `Rejected`）、反应重放与结构化事件；定义三态玩家投影契约（当前可见 / 已探索不可见 / 从未探索）与 3D 只读投影数据结构 | 无存档目录即可完成施法/攻击、暂停、反应应答与结算；门后隐藏内容差异双盲测试通过 |
| **[Phase 2](phases/phase-2.md)**<br>SQLite 服务端 + 首场景闭环 | 落地 Linux ext4 准入、SQLite WAL `schema 1`、最小认证、`(campaign_id, actor_id, command_id)` 幂等优先于 `expected_revision` 的事务顺序、HTTP/SSE `Last-Event-ID`、`rusqlite::backup` 在线备份；前端完成「山间观星台 · 法师的飞弹」首场景（HD-2D 立牌、飞弹悬停、护盾术零预选与 3D 力场、确定性 3D 骰子、纯 2D 降级） | 手机竖屏完成飞弹/攻击命中两种护盾术选择；断线、重启与双设备竞态可核对结果；四档视口与玩家投影无泄露；启动 iOS Safari / Android Chrome 测量基线 |
| **[Phase 3A（首个 MVP 验收点）](phases/phase-3a.md)**<br>短冒险与单模型 DM Harness | 预设角色 + **单个可配置模型** DM Harness（阶段状态机、类型化工具、玩家已知/DM 上下文隔离、异步叙事重试、禁止持写事务调模型）+ 探索/对话基础 2D/3D 界面 | 玩家独立完成一场约 **20–30 分钟原创合成短冒险**（串起 NPC 对话、线索、探索、技能检定、战斗反应、战利品与中断续玩）；**至少一处由自由输入改变情节走向**，重连后 NPC 仍记得既发事实；采集延迟、成本、工具失败与玩家纠正数据 |
| **[Phase 3B](phases/phase-3b.md)**<br>完整 2D 面板 + 复杂 3D 战场 | 补齐精美 2D 角色卡、装备背包（负重/卷轴/充能）、动作经济分组法术技能栏与 `asset-catalog.json` 兜底映射；补齐 3D 多高程/`terrain_volumes`、掩体、双态门、水下容积雾、动态光源、战争迷雾、6 种 AoE/持续区域、ToTM 分带舞台、飞行/变形/召唤/骑乘/`step-ai` 分步演出 | 上述全部战斗与空间机制均可正常操作与渲染，移动端渲染档位与 WebGL 降级回归通过 |
| **[Phase 4](phases/phase-4.md)**<br>建卡成长、长战役与多模型路由 | 抽离 `crates/dnd-core` 首批模块（建卡/职业/成长、世界时间/任务时钟、实体/知识/长期记忆、DM-only 导演与感官简报）接入 SQLite；基于 Phase 3A 实测数据拆分 `router_fast` / `rules_strong` / `narrator` 多模型路由 | 同一战役跨多次会话保持角色、任务、记忆与已知事实一致；供应商切换与迟到响应不破坏状态 |
| **[Phase 5](phases/phase-5.md)**<br>非战斗扩展、加固与发布 | 完成 SRD 合规核查后抽离 `crates/dnd-core` 二批模块（宝藏、旅行/追逐/技能挑战、合规化据点/堡垒）；完成私有部署认证加固（HTTPS/令牌轮换/审计）、隐私审计、在线备份还原独立位置续玩演练、真机回归；按需推进 PWA 与 `gltf-3d` 模型扩展包 | 通过隐私审计、灾备还原续玩与真机回归验收，达到对外/私有发布标准 |

## 7. 既有设计资产对照表

| 文档 / 目录 | 当前状态 | 定位与说明 |
| --- | --- | --- |
| [decisions/2026-11-30-web-transaction-authority-rfc.md](decisions/2026-11-30-web-transaction-authority-rfc.md) | **沿用（权威基线）** | SQLite WAL 唯一事务权威、`schema 1`、UUID v4 幂等、在线备份与 Linux ext4 准入依据（D-01–D-10） |
| [archive/2026-12-20-PLAN-review.md](archive/2026-12-20-PLAN-review.md) | **已归档（已融合）** | 2026-12-20 路线图审查意见原文，全部核心建议已合入本文 |
| [WEB-ASSET-STYLE.md](WEB-ASSET-STYLE.md) | **沿用** | 2D 写实奇幻视觉基准（「山间观星台」）、色板、导出格式与 24 px 图标规范 |
| [images/web-assets/README.md](images/web-assets/README.md) | **沿用（Phase 0 已分层）** | 334 份图像（约 210.4 MiB），已完成 LF 校验、四类用途表 [asset-usage.json](images/web-assets/asset-usage.json) 与首屏清单 [first-scene-manifest.json](images/web-assets/first-scene-manifest.json)（见 [Phase 0 验收报告](phases/phase-0-report.md)） |
| [web-p0-prototype/README.md](web-p0-prototype/README.md) | **沿用** | 手机竖屏 2D 容器尺寸、五大核心状态与触控热区（≥44×44 CSS px）基线 |
| [DM-HARNESS-DESIGN.md](DM-HARNESS-DESIGN.md) | **沿用并扩展** | 六类自动化设置与「遭遇 > 场景 > 存档默认」三层优先级基线，Phase 3A 接入最小 Harness 硬约束 |
| [WEB-MIGRATION-PLAN.md](WEB-MIGRATION-PLAN.md) | **参考基线** | 保留合成场景反应语义与两类故障窗口对照；Web 存储已按 RFC 切至 SQLite WAL `schema 1` |
| [WEB-ASSET-PLAN.md](WEB-ASSET-PLAN.md) | **沿用（Phase 0 已修编）** | 2D 界面/角色/物品/图标规划保留；原 P5 逐遭遇预画 2D 战术底图、地表过渡块与帧动画批次已由程序化 3D 舞台替代（见 [Phase 0 验收报告](phases/phase-0-report.md)） |

## 8. 关键工程红线、核心回归矩阵与验收命令

### 工程红线

1. **隐私与三态玩家投影红线**：严禁将 `combat-sim --player` 的文本名称替换直接当作 Web 权限边界；服务端必须对快照、回执、SSE 补发、可达格、路径提示、AoE 预览与素材请求执行统一三态过滤，隐藏信息在离开服务端前即被裁剪。
2. **确定性骰子与幂等顺序红线**：3D 骰子动画只演绎 Rust 引擎已提交且允许玩家查看的点数；变更命令必须先按 `(campaign_id, actor_id, command_id)` 幂等查重，再校验 `expected_revision`，杜绝重掷、误判过期或双扣资源。
3. **版权 SRD 与可靠性红线**：永不提交版权规则书、私人存档、DM 秘密或私钥；跟踪数据与 **Rust 源码内置表**须符合 SRD 边界并核对 [NOTICE](../NOTICE) 署名；根 `Cargo.toml` 始终保持 `[profile.release] panic = "unwind"`。
4. **移动端 WebGL 与降级红线**：3D 战场使用 `InstancedMesh` 批处理与纹理复用、限幅 DPR、提供低耗档与 WebGL 上下文丢失恢复；**WebGL 不可用时必须可通过纯 2D 操作完成回合与反应选择**。

### 核心自动化回归矩阵（待实现阶段逐项取证）

飞弹待决窗口在伤害结算前提出，[待决时骰值前缀为空](../crates/combat-sim/tests/combat_ready.rs#L619)；因此必须同时纳入[攻击命中后触发护盾术的场景](../crates/combat-sim/tests/combat_ready.rs#L691)，才能证明重启后保留了已掷出的原攻骰。

| 场景 | 通过条件 | 阶段验收编号 |
| --- | --- | --- |
| 飞弹触发护盾术 | 待决前不结算伤害；使用后免疫飞弹，放弃时保留护盾资源，最终效果只应用一次 | A1B-2 / A2-3 |
| 攻击命中后重启 | 恢复同一反应窗口和原攻骰，继续结算时不重掷 | A1B-3 / A2-3 |
| 多目标连续反应 | 已回答窗口不再出现，恢复到第一个未回答窗口 | A1B-3 / A2-3 |
| 双设备分别使用与放弃 | 只有一次回答生效，另一端收到最新状态 | A2-5 |
| 提交前崩溃 | 遭遇、队伍、回执与事件均无部分写入 | A2-6 |
| 提交后响应丢失 | 同 ID 同内容重试返回原结果，不重复扣费或追加事件 | A2-7 |
| 门后隐藏单位移动 | 玩家快照、路径预览、素材请求与 SSE 补发均不暴露变化 | A1B-5 / A1B-6 / A2-8 / A3B-7 |
| WebGL 上下文丢失 | 玩家可继续应答，重建画面不产生新命令 | A2-10 / A3B-8 |
| 模型超时或重复调用 | 已提交结算保持不变，叙事可独立恢复 | A3A-5 / A4-6 |

### 统一验收命令

在**没有相邻 TalkDND 仓库的干净检出**中执行：

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check
cargo run --package combat-sim -- --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check
uv run --project tools/pdf2md pytest
```

> Phase 2 起新增 `web/` 构建、类型检查、四档视口自动化测量与 `crates/web-server` 故障注入回归，具体命令随脚手架落地同步补入本节与 `AGENTS.md`。
