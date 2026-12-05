# WebDND

面向手机竖屏优先体验的独立 AI-DM D&D Web RPG 项目（由 TalkDND 拆分独立演进）。

## 目录结构

| 路径 | 说明 |
|------|------|
| `crates/combat-sim/` | 数据驱动的 D&D 2014/2024 战斗引擎与规则检定库 |
| `crates/advancement-lock/` | `combat-sim` 依赖的共享状态/锁边界库（后续随 SQLite 迁移可按需解耦） |
| `rules/combat/` | 随包分发的 SRD 5.1 / 5.2.1 战斗数据（`common/`、`2014/`、`2024/`） |
| `rules/defaults/` | 默认桌规裁定文本（`rulings.md`、`rulings-2014.md`、`rulings-2024.md`） |
| `rules/chargen/` | 职业、武器与建卡选项数据 |
| `tools/pdf2md/` | 可选的本地规则书 PDF → Markdown 转换工具（Python，经 `uv` 运行） |
| `docs/` | 架构计划、Web P0 手机竖屏原型、视觉规范、事务 RFC 与设计素材 |

## 预览 Web P0 原型

在仓库根目录启动本地静态服务后访问原型索引页：

```bash
uv run --no-project python -m http.server 8137
# 浏览器访问 http://127.0.0.1:8137/docs/web-p0-prototype/index.html
```

## 构建与检查

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --package combat-sim
./target/debug/combat-sim --campaign crates/combat-sim/tests/fixtures/rulesets/real-2014.yaml content check
./target/debug/combat-sim --campaign crates/combat-sim/tests/fixtures/rulesets/real-2024.yaml content check
```

## 版权与许可

- 代码（`crates/`）与原创设计文档：MIT，见 [LICENSE](LICENSE)。
- `rules/combat/` 战斗数据取自 SRD 5.1 与 5.2.1，采用 CC-BY-4.0，署名见 [NOTICE](NOTICE)。
- 「Dungeons & Dragons」「D&D」为 Wizards of the Coast 商标。本项目为非官方爱好者作品。
