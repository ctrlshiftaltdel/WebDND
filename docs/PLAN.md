# WebDND 设计与路线图

> WebDND 是从 TalkDND 独立拆分出来的手机竖屏优先 AI-DM Web RPG 项目，独立演进与发版。

## 产品方向

- **形态**：面向手机竖屏（360–430 CSS px，320 px 可用宽度无横向溢出）的 Web RPG，桌面与横屏为渐进增强。
- **专用 DM Harness**：将原本依赖通用编码 Agent 遵守的桌规纪律，固化为服务端状态机、类型化工具、权限边界与玩家可见投影。
- **多模型路由**：按任务复杂度路由模型（快速意图/简单裁定、复杂规则、叙事与 NPC），确定性机械结算与掷骰始终由 Rust 引擎完成。
- **核心复用**：直接基于 `crates/combat-sim` 与 `rules/`（5e SRD / 5.5e SRD 及本地解锁扩展）推进。

## 已定存储与事务边界

详见 [Web 事务权威 RFC](decisions/2026-11-30-web-transaction-authority-rfc.md)：

- **唯一事务权威**：每场 Web 战役使用单个 SQLite WAL 数据库（独立格式标识与 schema 1），领域状态、命令结果与玩家可见结算事件同事务提交；重连按服务端事件序号与当前玩家可见权限补发。
- **幂等与反应**：客户端生成 UUID v4 命令 ID，重试沿用同 ID（同 ID 不同内容拒绝）；待决反应持久化并由玩家显式确认或放弃，原骰值不重掷、资源不重复扣减。模型叙事在结算后另存并关联原命令，生成失败不阻塞或重做结算。
- **首版范围**：从新档开始，不兼容、不导入、不迁移 CLI 旧档，不做 Markdown/YAML 导出或文件回写。
- **服务端边界**：首版仅面向 Linux 单机本地 ext4（不使用网络盘、FUSE 或同步目录承载 WAL）；灾备通过 SQLite 在线备份并还原到独立位置演练续档。
- **进程可靠性**：服务端保持 `panic = "unwind"` 与请求级隔离，不使用 `panic = "abort"`。

## 待冻结的技术选型

以下方向在 P0 阶段冻结后开始实施：

1. **服务端框架**：如 Rust Axum + Tokio，及 `rusqlite`（`bundled` + `backup`）版本锁定与 Linux C 工具链验证。
2. **前端技术栈**：如 React / TypeScript / Vite、可选 PWA 与 2D 战术地图库。
3. **部署与认证**：单人本地/私有部署模型、传输安全与首写入口保护。
4. **交互细节**：行动建议数量范围、真机（iOS Safari / Android Chrome）验收基线。

## 分期概览与既有设计资产

| 阶段 | 目标 | 相关设计文档 |
|------|------|--------------|
| **P0** | 架构基线与手机竖屏原型 | [web-p0-prototype/README.md](web-p0-prototype/README.md) · [WEB-ASSET-STYLE.md](WEB-ASSET-STYLE.md) · [WEB-ASSET-PLAN.md](WEB-ASSET-PLAN.md) |
| **P1** | 首个合成 SRD 竖屏闭环（待决反应 + 原骰续跑 + SQLite WAL 故障恢复） | [WEB-MIGRATION-PLAN.md](WEB-MIGRATION-PLAN.md) |
| **P2** | 专用 DM Harness 与单模型接入 | [DM-HARNESS-DESIGN.md](DM-HARNESS-DESIGN.md) |
| **P3–P4** | 完整 Mobile-first 游玩与多模型路由 | — |
| **P5** | 二维战术地图（复用空间规则内核） | — |
| **P6–P7** | 长战役连续性、PWA/私有部署与 Web 正式发布 | — |
