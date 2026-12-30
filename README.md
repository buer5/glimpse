# Glimpse

**English** | [中文](README_ch.md)

A Windows desktop AI companion that lives in a corner of the screen:

-   ask about anything on screen: an error, a page, a document;
-   switch to **Agents** and it reads and edits files, runs PowerShell, and fetches web pages, within the permissions you set;
-   a calendar, todos, reminders and routines, each a sentence away in the chat;
-   answers from the documents you add to its knowledge base, more tools from MCP servers, a memory of your habits and projects, and slash commands for everyday work.

Built with Tauri 2 (Rust) and React. It works with any OpenAI-compatible API, Gemini or Claude.

**Download:** [Releases](https://github.com/buer5/glimpse/releases)

![Home in the big window](docs/screenshots/studio.png)

|  |  |
| --- | --- |
| ![An agent run and the files it changed](docs/screenshots/agent.png) | ![The small window as it opens](docs/screenshots/home.png) |
| An agent run and the files it changed | The small window: what to keep in mind today |
| ![Reminders](docs/screenshots/reminders.png) | ![Slash commands](docs/screenshots/commands.png) |
| Reminders | Slash commands |

## Features

-   **Chat**: ask anything; attach the current screen, drop files on the orb, or paste a screenshot. Say things like “design review tomorrow at 3pm” or “add milk to my todos” and it is done: new items take effect at once and can be undone, while changes and deletions ask first on a confirmation card.
-   **Screen glance**: press `Alt+Shift+G`, or pick 扫一眼 in the corner orb's right-click menu, to scan the screen. In normal scan mode it also takes a look when you pause, and speaks up at once only about what cannot wait; the rest is put aside behind a dot until you are back from a break. Tips and small talk you leave unopened come less and less often, and the × on one asks for less of the like. Background scans read code editors, terminals and documents as text and send other windows as smaller screenshots.
-   **Four Modes & Resident Desktop Control (Skydive)**: switch seamlessly across **Fast**, **Deep**, **Voice**, and **Control** modes in the panel, Studio, `Ctrl+K`, or via `Alt+Shift+C`. Inspired by **openSkydive** (`MIT` License) that looks at the screen and its controls in one go (the GPU keeps the picture at hand, and only real changes are sent), snaps clicks to the control they are meant for, plans several actions per round, keeps one connection open to a realtime model (OpenAI Realtime over WebRTC or WebSocket, Gemini Live) when one is set for desktop control, runs simple requests such as opening an app without a model, and works in a `WDA_EXCLUDEFROMCAPTURE` floating bar that turns into a cloud saying what the current step is for while it runs, points things out by drawing on the screen with a pointer that flies out of the cloud, duplex AEC voice barge-in steering, cloud/local/hybrid UseAPI routing, Guide (it draws the next step for you to do)/Confirm/Guarded-Auto tiers, `Esc+Esc` or a shake of the mouse as kill switch, sending, deleting and paying only after you press Allow by hand, a pause while you use the mouse or keyboard yourself, and desensitized SQLite audit logs.
-   **Built-in `ComputerUse` Tool (On-Demand GUI Subtasks)**: Chat, deep Agents, Bots, Teams, and Routines can call `ComputerUse` directly; chat asks once before it starts, Agents follow the 5-level permission modes (`ReadOnly` refuses it). The status cloud shows on the desktop while it runs, each step streams into the conversation, and hooks are released on exit.
-   **Show it once, have it done again**: record a chore from the Skydive bar and run it later by its name. Every step looks for its control by name, and a model is asked only where the window looks different. Passwords are never recorded, and deleting or sending still waits for your yes.
-   **Global Selection Menu**: drag or double/triple-click text in any app to open a `WS_EX_NOACTIVATE` floating toolbar for **Translate** (Google → Microsoft fallback or both at once, + Light-tier **AI Translate**) and **Explain** without altering your clipboard when UIA selection is supported.
-   **Two-Way Calendar & Todo Sync + 3-State CRUD Matrix**: bidirectional Google Calendar/Tasks, Microsoft Graph Calendar/To Do, and iCloud CalDAV sync (`DPAPI` encrypted), plus per-domain `allow / ask / deny` permissions strictly isolated from file/command modes.
-   **Agents**: Read / List / Glob / Search (regex) / Edit / Write / Command / WebFetch, read-only subagents for research, a task list, and native tool calling with a text-protocol fallback. Five permission modes: Plan, Read-only, Default, Auto, Turbo; a finished plan runs from the composer with one click.
-   **Colleagues**: `@Lead`, `@Scout`, `@Builder` and `@Critic` (and any you add) each bring their own rules, model tier and permission ceiling. Start a message with `@Name`; a colleague that ends its reply with `@Other what to do` hands the work on in the same conversation, up to 6 times. Agents in different conversations run side by side.
-   **Projects**: `/project <name>` puts a conversation in a project. Conversations and agents there share the project's instructions and memory, what they learn stays in the project, and agents work in its folder. Manage them on the 项目 page of the big window, or describe a new one there and Glimpse asks what it needs and sets it up: name, folder, instructions and project memory.
-   **Glimpse Studio**: the big window, opened by double-clicking the tray icon or the corner orb, `Alt+Shift+Space` or 在大窗口里打开 at the top of the small window. The first time, a tour walks you through the real pages (again from Settings → 通用, where each major version has its own). It opens on a home overview (today's schedule, todos, Bots at work, what waits on you, recent conversations) and holds conversations (two side by side if you like), planning (schedule, todos, reminders, routines and what they made), projects, Bots (each colleague with its own conversation, live status, routines and made things), Agent Teams, the ecosystem (skills, MCP, memory book, knowledge base, always-on node, token dashboard) and all settings. `Ctrl+K` opens a command palette over all of it.
-   **Built-in browser 2.0**: links open in a multi-tab panel beside the conversation in the big window, with an isolated browser profile, downloads saved as project artifacts, one-click web clipping into your knowledge base or notes, routine web page watching, and screenshot vision reading for canvas/chart pages. Agents browse, click and fill in forms while you watch, and **Take over** pauses the agent whenever you step in.
-   **Skills, MCP Manager & Template Packs**: package reusable workflows (prompt + tools + template) as Skill Packs for Bots and Agents; browse, install, start/stop and inspect persistent call logs in the Ecosystem MCP Manager; import/export v2 template packs (skills, Bot configs, project templates).
-   **Always-on Node (24/7)**: run a lightweight headless Glimpse node on your LAN / Tailscale Linux host so Bots, routines and web watches continue while your PC sleeps, with job dispatch, result sync and automatic backup replication.
-   **Token ledger & statistics dashboard**: every call is recorded locally in 15-minute buckets by kind (new input, cache writes, cache reads, reasoning, output). Glimpse Studio shows them as an overview (tokens, cost, calls, cache hits and output over time, shares by model and by use, daily/hourly heatmaps) and by conversation (per-turn token and context curves, cold-cache/compaction markers), with CSV export.
-   **Silent screen scan summaries**: every privacy-cleared scan records a short structured summary into a local 50-row / 24h SQLite ring buffer (zero extra tokens when unchanged). The read-only `ScreenScans` tool is shared by Chat, Agents, Bots and Routines; the composer can attach recent summaries strictly to the session layer (Layer 4) without invalidating the 4-layer prompt cache.
-   **Team**: put several Bots in a group chat, where they think and answer at the same time, or when called with `@`, and hear at once what the others say, and where you can talk to some of them (or they to each other) in private; they also speak up by themselves when something is worth it; or give them a goal: the lead splits it into task cards on a shared board, idle Bots claim them and work in parallel, message each other as they go, and the lead writes the report at the end.
-   **Questions**: when an answer matters, the assistant or an agent asks with a card of options, and goes on once you pick or write one.
-   **See the changes**: edits expand into red and green lines; after a run, the changed files are listed under the answer with an **Undo** button. A run bar shows what the agent is doing and for how long.
-   **Today**: a line written for the day, the weather where you are, what is due with a few suggestions, the top news, this day in history and a quote. Open it any time from Today in the small window's menu or with `/today`; to have it open by itself the first time you open the panel each day, turn it on in Settings → 通用. The city follows your IP address, or pick one there. Chat and agents can look up the same live data (weather, news, exchange rates).
-   **Voice**: hold Alt+V and talk, or say the wake word ("嗨闪念" / "Hey Glimpse"). What you say appears next to the orb as you speak, it is sent when you pause, and the answer shows in the same bubble and is read aloud. The mic button in the composer types what you say. Speech is recognised on your machine (SenseVoice on sherpa-onnx); download the model in Settings → 语音.
-   **Calendar**: local events you can add, edit and repeat; Google, Outlook and iCloud calendars can be subscribed to read-only by their iCal address (Settings → 日历与同步). The orb tells you before an event starts.
-   **Todos**: due dates, priority and lists.
-   **Reminders**: say “remind me in 30 minutes”, type `/remind 18:30 standup`, or use 提醒 on the schedule page. A Windows notification and the orb tell you when it is due, and the home screen lists what is next.
-   **Routines**: something Glimpse does on its own at a set time, such as summing up the day's events and weather at 8:30 on workdays or checking for new releases each day. Each run is compared with the last one, and the orb speaks up only when there is news. A routine can also watch a folder and go through each new document that lands there. Longer results, such as a weekly report draft, are kept under 成品 to edit and export. Ask in the chat or set one up under 例行 on the schedule page, starting from one of seven templates.
-   **Knowledge base**: add files or folders under 生态 → 知识库 in the big window (text, Markdown, Word, PDF and more). They are indexed in the background, and chat and agents search them, as well as past conversations, when answering.
-   **MCP connectors**: paste a launch command or a Claude / Cursor style JSON config under 生态 → MCP in the big window to add an MCP server; its tools work in chat, Agents and voice. Read-only tools run directly, tools that change data ask first, and each tool can be set to ask, allow or off. With more than 15 tools connected, the model looks up the ones it needs instead of receiving them all.
-   **Memory**: habits, preferences and ongoing projects, used in later conversations.
-   **Sessions**: each conversation remembers whether it is a chat or an Agents session. Hover over your message to edit and resend it.
-   **Updates**: Settings → 通用 → 检查更新, or `/update`; one click installs the new version once its SHA-256 matches the release.
-   **Token ledger**: every call is recorded locally by use and by kind (new input, cache writes, cache reads, reasoning, output) in 15-minute buckets; `/cost` shows today's split, cache hit rate and cost from the prices you set per model, and saved model setups switch in one click, with one of them as a backup that takes over while the main connection is limited or down.
-   **Commands**: type `/` for the list: `/today`, `/goal`, `/plan`, `/detail`, `/btw`, `/rewind`, `/diff`, `/remind`, `/cost`, `/context`, `/compact`, `/export` and more.

Agent replies stay short. `/detail` writes out the full version of the last answer, shown once and kept out of the context.

## Files

```
glimpse/
├── src/                    React front end
│   ├── capsule/            the corner orb
│   ├── panel/              the small window: chat, history, notes, schedule, memory
│   ├── skydive/            top floating Skydive control bar
│   ├── selection/          no-activate global selection translate/explain popup
│   ├── workspace/          Glimpse Studio, one folder per page: home, chat, planning, projects, bots, ecosystem, settings, browser
│   └── shared/             IPC bindings, types, icons, controls and the agent run cards both windows use
├── src-tauri/              Rust back end
│   └── src/
│       ├── engine/         agent loop, tools, computer_use (openSkydive MIT kernel), connectors, voice
│       ├── llm/            providers (OpenAI-compatible, Gemini, Claude), prompts, quota
│       ├── storage/        config, SQLite history, sync accounts, audit logs
│       └── win/            diff screen capture, UIA, Raw Input, DPAPI, window helpers
└── docs/screenshots/       images for the READMEs
```

## Quick start

1.  Download `Glimpse_<version>_x64-setup.exe` from [Releases](https://github.com/buer5/glimpse/releases) and run it. It installs for the current user, with no admin rights needed.
2.  Open Settings → 模型与计费, and fill in the API endpoint, model names and key.
3.  Click the orb to open the small window. Switch 对话 under the composer to **Agents** when you want it to work on files.

## Data and privacy

Everything Glimpse keeps lives in `~/.glimpse`:

| What | Where |
| --- | --- |
| Settings | `config.json`. The API key is encrypted with Windows DPAPI and only decrypts for your account on this machine |
| Conversations, memory, reminders, usage, activity pulse | `glimpse.db` |
| Diagnostics | `logs/`: step sizes, timings and errors only; key-like strings are masked |
| Long tool output, pasted images | `spill/`, `pasted/`, cleaned up automatically |

-   Screenshots are used once and deleted. Unpinned conversations are kept for 30 days by default (3, 7, 30, 90 days or forever in Settings); pinned ones are kept until you remove them.
-   The activity pulse notes only which app is in front, every 15 seconds while you are at the computer, and keeps 31 days; `/pulse` shows today's. `/scans` shows why the last background scans spoke up or stayed quiet.
-   On the battery, background scans space out and pause below 20% charge.
-   Set `GLIMPSE_HOME` to keep the data somewhere else.
-   The default agent workspace is `~/.glimpse/workspace`; change it in Settings → Agents 与权限.

## Build

You need Node.js, pnpm and Rust (MSVC toolchain).

```powershell
pnpm install
pnpm tauri dev                 # run in development
pnpm tauri build               # installer in src-tauri/target/release/bundle/nsis/
cd src-tauri; cargo test       # back-end tests
```

One-click sign-in for Google and Microsoft calendars needs your own app registrations at build time, in the environment or in `.env.local` (not committed). Without them the settings ask for a client ID.

```ini
GLIMPSE_GOOGLE_CLIENT_ID=      # OAuth client, type "Desktop app"
GLIMPSE_GOOGLE_CLIENT_SECRET=
GLIMPSE_MICROSOFT_CLIENT_ID=   # "Mobile and desktop applications", redirect URI http://localhost
```

See [CHANGELOG.md](CHANGELOG.md) for what changed in each version.

## License

[MIT](LICENSE)

The Bot avatars run the animation engine of [bloub](https://github.com/jeremy-prt/bloub) by Jérémy Perret (MIT, see `src/shared/bloub/LICENSE`).
The per-conversation token view is adapted from [agent-hud-open](https://github.com/jazzenchen/agent-hud-open).
