# Glimpse

[English](README.md) | **中文**

常驻屏幕角落的 Windows 桌面 AI 伙伴：

-   屏幕上的东西随时问：报错、网页、文档；
-   切到 **Agents**，它在你设定的权限下读写文件、运行 PowerShell、抓取网页；
-   日程、待办、提醒和例行任务，在对话里一句话就能办；
-   读你放进知识库的文档，接入 MCP 服务扩展能力，记住你的习惯和项目，还有一套日常用的斜杠命令。

基于 Tauri 2（Rust）和 React，支持任意 OpenAI 兼容接口、Gemini 和 Claude。

**下载：** [Releases](https://github.com/buer5/glimpse/releases)

|  |  |
| --- | --- |
| ![Agent 任务和改动的文件](docs/screenshots/agent.png) | ![首页和接下来的提醒](docs/screenshots/home.png) |
| Agent 任务和改动的文件 | 首页：接下来的提醒 |
| ![提醒](docs/screenshots/reminders.png) | ![斜杠命令](docs/screenshots/commands.png) |
| 提醒 | 斜杠命令 |

## 功能

-   **对话**：随时提问，可以附带当前屏幕、把文件拖到小球上，或者粘贴截图。说「明天下午三点和设计组过首页」「把买牛奶加进待办」这类话会直接办好：新建的直接生效并可撤销，修改和删除先弹确认卡片。
-   **扫一眼**：按 `Alt+Shift+G`，或在角落小球的右键菜单里选「扫一眼」；正常扫描模式下，你停下来时它也会看一眼，有值得说的才开口。后台扫屏遇到代码编辑器、终端和文档时读窗口文字，其他窗口发缩小后的截图。
-   **Agents**：Read / List / Glob / Search（正则）/ Edit / Write / Command / WebFetch，只读子代理做调研，任务清单，原生工具调用并以文本协议兜底。五档权限：Plan、只读、默认、Auto、Turbo；Plan 写好的计划在输入框上方一键执行。
-   **Agent 同事**：@Lead、@Scout、@Builder、@Critic（以及你添加的）各有职责、模型档位和权限上限。消息以 `@称呼` 开头就由他来做；同事回复最后一行写「@另一位 要做的事」会在同一段对话里接力，最多 6 次。不同对话里的 Agent 可以同时干活。
-   **项目**：`/project 项目名` 把对话归进项目。项目里的对话和 Agent 共用项目说明和项目记忆，记下的事只留在项目里，Agent 在项目文件夹里工作。在 设置 → Agents 里管理。
-   **Glimpse Studio 大窗口**：双击托盘图标或角落小球、按 `Alt+Shift+Space`，或点小窗里的「展开到大窗口」打开，包含对话（可并排两段）、项目、Bots（每个 Bot 有自己的对话、实时状态、例行任务和成品）和 Token 面板。
-   **看得见的改动**：展开修改记录就是红绿对照；每轮结束后，答复下方列出改过的文件，带「撤销」按钮。运行状态条显示 Agent 正在做什么、用了多久。
-   **Today**：为今天写的一句话、所在地的天气、今天的提醒和几条建议、几条新闻和一言。对话页顶栏的日历按钮或 `/today` 随时打开；想每天第一次打开面板时自动显示，在 设置 → 感知 → Today 打开。所在地默认按 IP 判断，也可以在 设置 → 感知与隐私 里选城市。对话和 Agents 都能直接查天气、新闻、汇率这些实时资料。
-   **语音**：按住 Alt+V 说话，或者说唤醒词（「嗨闪念」「Hey Glimpse」）。说的话边说边显示在小球旁，停下来就发送，回答显示在同一个气泡里并读出来。输入框的麦克风按钮把说的话填进输入框。语音在本机识别（sherpa-onnx 上的 SenseVoice），在 设置 → 语音 下载模型。
-   **日程**：本地日程可增删改，支持重复；Google、Outlook、iCloud 日历可以用 iCal 地址只读订阅（设置 → 连接），开始前由小球提醒。
-   **待办**：截止日期、优先级和清单。
-   **提醒**：说「半小时后提醒我」、输入 `/remind 18:30 开会`，或者在日程页的「提醒」里添加；到点由小球提醒，首页会列出接下来的提醒。
-   **例行任务**：到点自动替你做一件事，比如工作日 8:30 汇总日程和天气、每天看看依赖有没有发新版。和上次结果比，有新情况才由小球告诉你。也可以盯着一个文件夹，新文档一到就提要点。周报初稿这类较长的结果存在「成品」里，可以修改和导出。在对话里说一句，或者在日程页的「例行」里从 7 个模板开始设置。
-   **知识库**：在 设置 → 连接 加入文件或文件夹（txt、Markdown、Word、PDF 等），后台建全文索引，对话和 Agent 回答时会查它，也会查过去的对话。
-   **MCP 连接器**：在 设置 → 连接 粘贴启动命令或 Claude / Cursor 格式的 JSON 配置即可接入 MCP 服务，对话、Agents 和语音都能用它的工具。只读工具直接执行，会改数据的先问你，每个工具都能单独设为询问、直接执行或关闭。接入的工具超过 15 个时，模型按需查找要用的工具，不再每次全部带上。
-   **记忆本**：记住习惯、偏好和进行中的项目，之后的对话自动用上。
-   **会话**：每段对话记住自己是 Chat 还是 Agents；鼠标悬停在自己的消息上可以编辑重发。
-   **更新**：设置 →「外观与自测」→ 检查更新，或者输入 `/update`，一键安装新版本。
-   **Token 账本**：每次调用按用途和种类（新输入、缓存写、缓存命中、推理、输出）记在本机，按 15 分钟分桶；`/cost` 看今天的明细、缓存命中率和按你填的单价算出的花费；多套模型配置一键切换。
-   **命令**：输入 `/` 查看全部：`/today`、`/goal`、`/plan`、`/detail`、`/btw`、`/rewind`、`/diff`、`/remind`、`/cost`、`/context`、`/compact`、`/export` 等。

Agent 的答复保持简短；`/detail` 给出上一次答复的详细版，只显示这一次，不进上下文。

## 文件结构

```
glimpse/
├── src/                    React 前端
│   ├── capsule/            角落小球
│   ├── panel/              对话、历史、记忆本和设置面板
│   └── shared/             IPC 接口、类型、图标
├── src-tauri/              Rust 后端
│   └── src/
│       ├── engine/         Agent 循环、工具、命令审查、提醒、主动扫描
│       ├── llm/            模型接入（OpenAI 兼容、Gemini、Claude）、提示词、额度
│       ├── storage/        配置、SQLite 会话与记忆、日志
│       └── win/            截屏、DPAPI、窗口工具
└── docs/screenshots/       README 用图
```

## 快速开始

1.  从 [Releases](https://github.com/buer5/glimpse/releases) 下载 `Glimpse_<版本>_x64-setup.exe` 并运行，按当前用户安装，不需要管理员权限。
2.  打开 设置 → 模型与用量，填写接口地址、模型名称和密钥。
3.  点角落小球打开面板；要它动手处理文件时，在顶栏打开 **Agents**。

## 数据与隐私

所有数据都在 `~/.glimpse`：

| 内容 | 位置 |
| --- | --- |
| 配置 | `config.json`，密钥用 Windows DPAPI 加密，只能在本机本账户解密 |
| 对话、记忆、提醒、用量、活动脉搏 | `glimpse.db` |
| 诊断日志 | `logs/`，只记录步骤长度、耗时和错误，像密钥的字符串会打码 |
| 长输出、粘贴的图片 | `spill/`、`pasted/`，自动清理 |

-   截图用完即删；未 Pin 的会话默认保留 30 天（设置里可选 3 / 7 / 30 / 90 天或永久），Pin 过的会一直保留。
-   活动脉搏只记前台是哪个应用：你在用电脑时每 15 秒记一次，保留 31 天，`/pulse` 查看今天的。`/scans` 查看最近几次后台扫屏为什么开口或安静。
-   用电池时后台扫屏间隔拉长，电量低于 20% 暂停。
-   设置环境变量 `GLIMPSE_HOME` 可以把数据放到别处。
-   Agent 默认工作区是 `~/.glimpse/workspace`，可在 设置 → Agents 修改。

## 构建

需要 Node.js、pnpm 和 Rust（MSVC 工具链）。

```powershell
pnpm install
pnpm tauri dev                 # 开发运行
pnpm tauri build               # 安装包在 src-tauri/target/release/bundle/nsis/
cd src-tauri; cargo test       # 后端测试
```

每个版本的变化见 [CHANGELOG.md](CHANGELOG.md)。

## 许可

[MIT](LICENSE)

Bot 头像的动画引擎来自 Jérémy Perret 的 [bloub](https://github.com/jeremy-prt/bloub)（MIT，见 `src/shared/bloub/LICENSE`）。
