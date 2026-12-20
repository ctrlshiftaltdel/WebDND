# WebDND Web 素材归档

归档包含 **334 份唯一图像**（155 PNG、156 SVG、23 WebP，合计 **220,616,458 字节**），对应十六批打样及两张补充截图中的 369 个来源条目。沿用「山间观星台」确认的写实奇幻基准，保留母版、导出变体、历史 2D 战术打样与合成界面截图。 [风格基准](../../WEB-ASSET-STYLE.md) · [素材规划（2D 界面 + 3D 舞台）](../../WEB-ASSET-PLAN.md) · [总计划](../../PLAN.md)

## Phase 0 资产治理与校验

为控制首屏体积并与「精美 2D 界面 + 程序化 3D 行动/战斗舞台」方向对齐，归档配套以下治理文件（均在 `.gitattributes` 统一 LF 下校验原始字节）：

| 文件 | 作用 | 当前基线 |
| --- | --- | --- |
| [manifest.json](manifest.json) | 334 份唯一归档图像的原始字节数、SHA-256、像素尺寸/`viewBox` 与 `aliases`（`aliases` 不重复计数） | 155 PNG + 156 SVG + 23 WebP = 334 份，220,616,458 字节 |
| [asset-usage.json](asset-usage.json) | 334 份归档路径的一对一用途分类（`master` / `reference` / `runtime` / `retired`） | `master` 54、`reference` 30、`runtime` 183、`retired` 67 |
| [first-scene-manifest.json](first-scene-manifest.json) | 首场景「山间观星台 · 法师的飞弹」优化运行时子清单（稳定公开 ID、来源、产物、尺寸、字节数、SHA-256 与无环回退 ID） | 23 项优化运行时资源，1,953,631 字节（零母版/截图/停用项） |

- **停用说明（`retired`，67 项）**：`tactical-p5/`（除 390 预览图外）、`forest-crossroads/`（除 `review/` 外）、`terrain-door/`（除 `review/` 外）、`creatures/art/cistern-tactical-base.png`、`regional-floor/*/timber-footbridge.png` 以及 6 份内嵌大图的多 MB `creatures/tokens/*.svg` 属于旧 P5 逐遭遇 2D 战术底图/过渡块/贴图棋子方案，已被程序化 3D 舞台与 HD-2D 立牌取代。原文件保留在归档中供历史参考，严禁纳入运行时加载清单。
- **首屏派生资源**：首场景头像与 24 px 简化法术图标分别复用同目录下既有派生产物 `p1-first-encounter/derived/avatars/{player,enemy-mage}-128.png` 与 `p0-export/icons/spell/{shield,magic-missile}-24.svg`，高分辨率 1254² 母版仅作来源留档，不进入首屏。
- **校验入口与复跑命令**（仓库根目录执行）：

```bash
uv run --no-project python tools/asset-validator/validate_assets.py
uv run --no-project python -m unittest discover -s tools/asset-validator -v
```

## 归档批次目录

| 批次目录 | 主要用途 | 当前治理状态 |
| --- | --- | --- |
| `style/` | 概念板、场景背景和角色立绘母版，作为色彩、材质和构图基准 | 母版 + 参考 |
| `encounter-p1-p3/` | 首遭遇与战役母版、24 px 规则/UI 图标及 390 预览 | 母版 + 轻量运行时 SVG + 参考 |
| `tactical-p5/` | 历史 2D 战术底图、摆件、覆盖层与棋子打样 | 已停用（`retired`）+ 预览参考 |
| `class/` | 建卡职业 24 px 图标、立绘母版和小屏预览 | 母版 + 轻量运行时 SVG + 参考 |
| `origins/` | 建卡背景与族裔母版、24 px 图标和预览 | 母版 + 轻量运行时 SVG + 参考 |
| `low-level/` | 低等级遭遇地点、角色与玩家资料母版 | 母版 + 参考 |
| `creatures/` | 生物肖像母版、24 px 剪影、未知占位及历史多 MB 棋子 | 母版 + 轻量运行时 SVG + 停用项 + 参考 |
| `items-spells/` | 物品与法术母版、64/256 px 派生图标与 24 px 类别 SVG | 母版 + 优化运行时图标 + 参考 |
| `brand/` | 品牌标志、网站图标、旧 TalkDND 字标与分享图 | 标志/图标运行时 + 旧字标/分享图参考 |
| [`exploration/`](exploration/README.md) | 密林古道、海岸渡口和荒原营地母版、WebP 与缩略图 | 母版 + 懒加载运行时 WebP + 参考 |
| `character-hud/` | 歌利亚/半身人头像、缺省图、观星台 WebP 与 24 px HUD/状态图标 | 母版 + 优化运行时 + 参考 |
| `forest-crossroads/` | 历史 2D 林间岔路底图、分片、地表与石阶打样 | 已停用（`retired`）+ 审阅参考 |
| `regional-floor/` | 林谷区域图、驿道石堡玩家楼层图（2D 概览保留）及历史木桥摆件 | 区域/楼层母版与懒加载 WebP + 木桥停用 + 参考 |
| `creature-expansion/` | 怪异生物与邪魔母版、优化肖像/棋子及揭示状态预览 | 母版 + 优化运行时 + 参考 |
| `ferry-items-spells/` | 医师工具包、侦测魔法、河谷渡牌母版与 64/256 px 派生图标 | 母版 + 优化运行时 + 参考 |
| `terrain-door/` | 历史 2D 土路/浅水四向过渡图块与两态木门贴图 | 已停用（`retired`）+ 审阅参考 |

另有两个历史静态验收样例目录位于本目录下（不计入 334 份主归档）：[`p0-export/`](p0-export/README.md)（提供 24 px 简化法术 SVG 派生）与 [`p1-first-encounter/`](p1-first-encounter/README.md)（提供首场景 128/512 px 派生头像）。

## 5.5e 补充批次历史说明

- **建卡与 HUD**：头像以脸部为中心，可裁为 128 px 圆形；缺省图用于无图的战役、地点或资料；HUD 图标配状态文字，SVG 按 24 CSS px 核对。[建卡与 HUD 预览](character-hud/review/390.png)
- **林谷与驿道石堡**：2D 区域图只叠加已知地标和路线，楼层图面向已探索区域，在 WebDND 中保留为非战斗探索概览图参考。[区域与楼层预览](regional-floor/review/mobile-390.png)
- **生物家族与渡口**：未揭示时使用通用占位，已识别后才展示专图；未鉴定物品保留通用外观与文字。[家族预览](creature-expansion/review/family-known.png) · [未鉴定预览](ferry-items-spells/review/unidentified.png) · [已鉴定预览](ferry-items-spells/review/identified.png)
- **历史 2D 战术打样（已停用）**：`forest-crossroads/` 与 `terrain-door/` 保留作为早期 2D 网格/门状态设计参考，WebDND 实战舞台改由程序化 3D 渲染实现。[木门历史参考](terrain-door/review/door-swap.png)

[生成母版提示词](source-prompts.json)记录补充批次中使用 ImageGen 生成的母版。静态样张用于设计与资产核对，实际资源请求、权限、交互与手机真机验收由 Phase 2–5 对应任务验证。

## 样张

概念板展示场景、角色立绘、法术图标与反应选项如何共用一套视觉语言。

![山间观星台四格概念板](style/concept-board.png)

旅店背景把琥珀灯光留给室内局部，并为叠加角色与对话留出低细节空间。

![低等级遭遇旅店场景](low-level/assets/inn-room.png)

分享图用同源观星台画面展示横版视觉基准。

![山间观星台横版参考图](brand/share/talkdnd-share-1200x630.png)
