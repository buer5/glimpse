# Changelog

## 4.1.2

-   **扫屏提醒分轻重**（[tact.rs](src-tauri/src/engine/tact.rs)、[tips.rs](src-tauri/src/storage/tips.rs)）：晚了会误事的才马上弹出来，比如正要做错难撤回的事、马上到点、报错卡住了你；其余先收进同一个对话，小球只亮小圆点，等你离开 5 分钟以上再回来时说一句「攒了 3 条提醒，有空看看」。
    -   「设置 → 感知与隐私 → 主动提醒」有三档：只说要紧的、适中、多说一点。默认适中。
    -   没点开的提醒和闲聊会越隔越久，点开一次就恢复；闲聊只在刚好有事可说时开口，和提醒至少隔 15 分钟，没人理时最少隔到 4 小时一次。
    -   说过的事 6 小时内不重复，要紧的隔 45 分钟可以再说；模型知道今天提过什么、你看没看，看过还没解决的可以给下一步。
-   **气泡**：鼠标放上去就不会消失；点 × 表示少提这类，同一件事三天内不再说。弹出来时你不在电脑前，回来会再显示一次；你在但没点开，就不再催。
-   **修复**：没看过的结果，小圆点会被下一次扫屏抹掉；闲聊会顶掉还没看的提醒。设置里「两次提醒至少隔多久」管的是多久看一次屏幕，名字改为「两次看屏幕至少隔多久」。

## 4.1.1

-   **群里说过的话都留得住**（[team_group.rs](src-tauri/src/engine/team_group.rs)、[GroupRoom.tsx](src/workspace/bots/GroupRoom.tsx)）：几个 Bot 同时说时，每个人说完就进群；之后听到别人的话，再接着往下说。边查边说的几段合成一条，名字下面写着「做了几步」，点开能看过程。点停止时，说到一半的也留下。
-   **一问就有人答**：没点名时，由刚才跟你说话的 Bot 马上接着答，同时看看还有没有人能补充，补充的人听完再说。直接写名字也算点名，不用 `@`；说「大家」「你们」或者打招呼，所有人一起回。被叫到的 Bot 没有回应时，会再问它一次。
-   **正在想的合成一行**：还没开口的 Bot 只在最下面占一行「Lead、Scout 在想」，有话说了才出现在群里。
-   **修复**（[agent.rs](src-tauri/src/engine/agent.rs)、[live.ts](src/workspace/chat/live.ts)）：Agent 和 Bot 写出来的话中途不见，包括没做完被提醒继续、连接断开、点了停止，以及几个对话同时结束时。任务卡中途断开时标为没完成，不再当作做完。

## 4.1.0

-   **录一遍，以后照着做**（[recorder.rs](src-tauri/src/win/recorder.rs)、[lesson.rs](src-tauri/src/engine/computer_use/lesson.rs)）：在 Skydive 条上点录制，把一件事做一遍，起个名字；以后在条上打这个名字，或让 Agent、例行任务「运行 名字」，就照着做。
    -   每一步按控件的名字和类型去找，窗口挪动或改了布局也能对上，这部分不用模型；找不到的那一步才交给模型。
    -   打的字从输入框里读，用中文输入法也对；密码框和隐私名单里的窗口不记录，做到那里会停下等你自己来。
    -   删除、发送、付款这类操作仍要你亲手点「允许」，连按两次 `Esc` 随时停下。
    -   大窗口「生态 → 录制」里可以改名、改要输入的文字、去掉多余的步骤；文字留空，就每次由你来填。
-   **备用模型**（[backup.rs](src-tauri/src/llm/backup.rs)）：设置 → 模型与计费 → 备用，从存好的配置里选一套。主接口限流、余额用完、出错或连不上时，自动换它接着回答，小球上会说一声；两分钟后再试原来的。用量按实际回答的模型记账。
-   **临时会话**（[team_group.rs](src-tauri/src/engine/team_group.rs)、[PrivateTalk.tsx](src/workspace/bots/PrivateTalk.tsx)）：群聊右上角点「私聊」，选一个或几个 Bot 私下说，在群聊旁边打开。Bot 之间也会自己开。
    -   群里只留一行灰色小字，如「Scout 私下找了你和 Lead · 2 句」，点开就能看；找你的、还没看过的带一个蓝点。
    -   每个 Bot 只读得到群里的话和自己在里面的临时会话，发给模型的内容里就没有别人的；搜索过去的对话、自动整理记忆和「照商量好的分工去做」也不会带上。你能看到所有的，也能加入他们一起聊。
-   **Bots 主动开口**（[musing.rs](src-tauri/src/engine/musing.rs)）：在对话、任务板、例行任务里，Bot 遇到该让人知道的事，会自己来找你、找一个或几个 Bot，或者到所在的群里说，群里标一行「主动开了口」。
    -   空闲时也会隔一阵用轻量模型看看最近的群聊、对话和待办，有值得说的才开口。默认开启，2 小时看一次、一天最多开口 5 次，在「设置 → Agents 与权限」里改。
    -   你离开电脑、有任务在跑、当天额度用完，或者上次之后没有新变化时，都不会去看。一个 Bot 一小时最多主动开 6 次群聊。
-   **引导按版本分开**（[Tour.tsx](src/workspace/Tour.tsx)）：新用户看「新用户引导」，从 3.x 升级的看「4.0 新功能」，以后每个大版本各有一套。「设置 → 通用 → 重走引导」里可以选看哪一套。
-   **谁该说话先想好**：没有点名时，先由轻量模型看这句话跟谁有关，只让相关的 Bot 回答；问大家意见时仍然一起说。`@所有人` 叫上全部。
-   **回复更像在聊天**：短句直接算说完，不再被催着多跑一次；没有新东西就不发；不带自己的名字开头。
-   **想清楚再说**（[bots.rs](src-tauri/src/storage/bots.rs)、[agent.rs](src-tauri/src/engine/agent.rs)）：单独对话、任务板、群聊各有一套说明，开口前先弄清要什么、依据在哪。深度档的 Bot 干活时想得更深，群聊里保持快。四个内置 Bot 的分工说明重写了，你改过的不动。
-   **Team 交接更完整**（[team.rs](src-tauri/src/engine/team.rs)）：任务卡写全背景和完成标准，小目标可以只有一张卡；交给后面队友的结果从 1500 字放宽到 4000 字，截断了会注明；总管汇总前先核对产出。拆任务的用量现在会记账。
-   **修复**（[computer_input.rs](src-tauri/src/win/computer_input.rs)）：操控桌面时能按带 `F` 字母的组合键了，比如 `Ctrl+F` 查找。
-   **修复**：对话压缩后 Bot 忘了自己的身份和权限说明；Bot 正在收尾时你补充的话会丢。

## 4.0.4

-   **操控桌面少等模型**（[planner.rs](src-tauri/src/engine/computer_use/planner.rs)）：记下每个模型带图和不带图时各要多久才开口。带图明显慢、窗口里的控件又够清楚时，先按控件清单做，需要看画面时模型会自己要。两种耗时都写进 `control.log`。
-   **扫屏更省**（[scan_guard.rs](src-tauri/src/engine/scan_guard.rs)）：同一个窗口连续两次没什么可说，就隔久一点再看，最长半小时；读文字的窗口（终端、代码、文档）没出现新内容或新报错时，不问模型。
-   **花费上限一直有效**（[ledger.rs](src-tauri/src/storage/ledger.rs)）：没设单价的模型，按每百万 token 输入 3 美元、输出 15 美元粗算进上限。用量统计里仍显示为没有单价。
-   **磁盘快满时先保住要紧的**（[room.rs](src-tauri/src/storage/room.rs)）：数据所在的盘不到 300 MB 时提醒你，并暂停扫屏记录、使用时长和知识库更新，把空间留给对话和设置；打不开数据时，启动会说明原因。
-   **更新包先校验再安装**（[updater.rs](src-tauri/src/engine/updater.rs)）：下载的安装包要和发布页上的 SHA-256 一致才会运行。

## 4.0.3

-   **Skydive 与 ComputerUse 更快**（[computer_use/](src-tauri/src/engine/computer_use)、[screen_feed.rs](src-tauri/src/win/screen_feed.rs)）：
    -   画面由显卡持续采集（DXGI Desktop Duplication），要看时马上就有；画面真的变了、动作的结果停稳了，才把新的一张交给模型。每张不超过 190KB。
    -   点击、按键和拖动直接发给系统，不再逐步移动光标；做完立刻接着做下一步。
    -   可以用实时模型：操控桌面用的模型填 OpenAI 的 Realtime 系列或 Gemini 的 Live 系列时，自动保持一条持续的连接，画面和你说的话随到随发。OpenAI 优先走 WebRTC，网络不通时走 WebSocket。
-   **点得更准**（[protocol.rs](src-tauri/src/engine/computer_use/protocol.rs)）：坐标统一按 0–1000 换算，兼顾缩放比例和多显示器；落点附近有控件时自动对准它的中心。图标又小又密，或者点了没反应时，放大那一块再看。
-   **随时打断**（[epoch.rs](src-tauri/src/engine/computer_use/epoch.rs)）：你一开口，还没做的动作马上作废，听完再接着做；画面突然变了、前面换了窗口，也会重新看过再动手。
-   **高亮框**（[spotlight.rs](src-tauri/src/win/spotlight.rs)）：动手前框出目标，不挡鼠标，也不会被截进画面。
-   **执行中也能切换 Guide 和 Drive**（[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)）：点短条上的按钮，马上换成教你做，或者直接动手。
-   **更稳妥**（[safety.rs](src-tauri/src/engine/computer_use/safety.rs)）：
    -   发送、删除、支付、下单和危险命令，要你亲手点「允许」才会做；说话可以拒绝，不能代替点击。
    -   出现密码管理器、锁屏或系统授权窗口时，停止采集画面并等着，你处理完再继续。

## 4.0.1

-   **日历账号在浏览器里登录**（[oauth.rs](src-tauri/src/engine/sync_connectors/oauth.rs)、[CalendarSection.tsx](src/workspace/settings/CalendarSection.tsx)）：在「设置 → 日历与同步 → 同步的账号」点「用 Google 登录」或「用 Microsoft 登录」，在浏览器里同意后自动回来开始同步。安装包没有带应用 ID 时，会先请你填自己注册的应用。
    -   等待时可以取消；Google 的权限没有勾全时会直接说明；同一个账号再登录一次，沿用原来选好的日历。
    -   浏览器的回应来得慢时也能收到。
    -   iCloud 需要 Apple 的 App 专用密码，页面上直接带你去生成。
-   **新版微信默认不扫屏**（[config.rs](src-tauri/src/storage/config.rs)）：默认名单加入 `Weixin.exe`；原来名单里有 `WeChat.exe` 的，升级时一并补上。

## 4.0.0

-   **漫游引导**（[Tour.tsx](src/workspace/Tour.tsx)）：第一次打开 4.0 时，带你在真实界面里走一遍：首页、对话、规划、Bots、Team、生态、通知、隐私、搜索、小球与快捷键；还没接模型时先带你去填。
    -   方向键前进后退，Esc 结束；走到设置时可以当场去改。
    -   想再看一遍，在「设置 → 通用」点「重走引导」，点左上角的 Glimpse 或按 `Ctrl+K` 也能找到。

## 4.0.0-beta.15

-   **群聊里大家同时说**（[team_group.rs](src-tauri/src/engine/team_group.rs)、[GroupRoom.tsx](src/workspace/bots/GroupRoom.tsx)）：你说一句，被点到的 Bot 同时开始想、同时用工具，谁先说完谁先发出来。有人说了话，立即转给还在忙的人，他们会顺着刚说的接着做；没来得及看到的，说完后补看一遍，有新东西才再开口。你随时插话也一样立即送到每个人手里。
-   **Team 的结果即时共享**（[team.rs](src-tauri/src/engine/team.rs)）：一张任务卡做完，结果马上告诉还在干活的队友。
-   **系统通知**（[notify.rs](src-tauri/src/engine/notify.rs)、[toast.rs](src-tauri/src/win/toast.rs)、[NotifySection.tsx](src/workspace/settings/NotifySection.tsx)）：回答写完、任务做完、等你同意或回答时，由 Windows 弹出通知，点一下就打开对应的对话、Bot 或 Team。
    -   「设置 → 通知」里，对话、Agent、Bots、Team、群聊、例行任务、提醒和日程、等我同意或回答，各自选怎么通知（系统通知、小球提示、两种都要、不通知）和什么时候通知（没在用 Glimpse 时、总是）。
    -   可以设置至少做了多久才通知；提示音的开关也在这里；「发一条试试」能马上看到效果。
    -   共享屏幕、全屏游戏和隐身时不弹通知。
-   **翻译引擎加了「稳定优先」**（[translate.rs](src-tauri/src/engine/translate.rs)）：在「设置 → 划词菜单 → 翻译」里选。Google 和 Microsoft 同时译，谁先好用谁的；两家都连不上时，用你的轻量档模型译出来。
    -   微软原来的取令牌接口已经停用，换成现在可用的接口；Google 也换了更不容易被限流的接口，原来的留作后备。三种选法都受益。
-   **设置里的数值**（[fields.tsx](src/workspace/settings/fields.tsx)）：平时只显示常用值的下拉，选「自定义」时才在左边出现输入框。

## 4.0.0-beta.14

-   **Skydive**（[computer_use/](src-tauri/src/engine/computer_use)、[AnnotateApp.tsx](src/skydive/AnnotateApp.tsx)、[pointer.ts](src/skydive/pointer.ts)、[annotate.rs](src-tauri/src/win/annotate.rs)）：
    -   安静做事：短条上写着当前这一步在做什么；你问的问题，答案显示在条的下方。
    -   光标住在云朵里：要做事时飞出来，移到目标点击、拖动，或者沿着笔画写字画线，做完飞回云朵。点击有涟漪，按快捷键时显示键帽。
    -   会在屏幕上批注：圈出、框选、划线、箭头、手绘线条、醒目文字、细线引出的小字、划掉、区间尺和计分牌，有五种颜色；画过的字和分数能接着改。批注不挡鼠标，也不会被截进画面，需要你同意时会框出是哪一处。
    -   操作时可以有轻微音效，在「设置 → Agents 与权限 → 操控桌面」里打开，默认关闭。
    -   Guide 档变成“教你做”：把下一步画在屏幕上，等你自己做完再讲下一步。
    -   更快：模型一边写计划，前面的动作一边就执行；默认用轻量档模型和最低思考强度，想换可以在设置里指定。
-   **Team 可以是群聊**（[GroupRoom.tsx](src/workspace/bots/GroupRoom.tsx)、[team_group.rs](src-tauri/src/engine/team_group.rs)）：拉几个 Bot 进群，说一句大家依次接话；用 `@` 点名就由它回答，Bot 之间也能互相点名。随时插话、停下、改名、换成员，聊好了可以直接分工去做。
-   **Team 可以删除**（[team.rs](src-tauri/src/engine/team.rs)）：侧栏每一行和 Team 顶栏都有删除，正在进行的会先停下。
-   **设置**（[fields.tsx](src/workspace/settings/fields.tsx)）：
    -   选数值的地方左边是输入框，右边是常用值和“自定义”，填多少都行。
    -   可以设置多久自动检查一次更新，多久同步一次日历账号和订阅，也可以关掉自动。
    -   Google 日历的授权范围收窄到日程读写和日历列表；已经连接的账号照常使用，下次重新连接时生效。
-   **用量页换成 Glimpse 的样式**（[UsageDashboard.tsx](src/workspace/token/UsageDashboard.tsx)）：五个数字排在图上方，点哪个图就看哪个；模型和用途各列一张占比表，点一行只看它；配色统一为单一蓝色的深浅。
-   **补间动画**（[app.css](src/styles/app.css)）：页面切换、标签和分段选择的滑动、按钮按下、新消息、任务卡、柱状图、进度条和数字都有过渡；系统设为减少动态效果时关闭。

## 4.0.0-beta.13

-   **Team 常驻 Bots 侧栏**（[BotList.tsx](src/workspace/bots/BotList.tsx)、[TeamBoard.tsx](src/workspace/bots/TeamBoard.tsx)）：写下目标、选好成员，总管拆成任务，成员并行去做、互相留言，最后汇总交付；做完后可以接着给同一个 Team 派活，它会带上这次的交付继续。
-   **大窗口发出消息后马上显示思考动画**（[commands.rs](src-tauri/src/commands.rs)）：从发出那一刻到第一个字出现，一直看得到它在想、想了多久。
-   **划词**（[selection_menu.rs](src-tauri/src/win/selection_menu.rs)、[ui_text.rs](src-tauri/src/win/ui_text.rs)）：拖选后松开鼠标就读取选中的文字，程序反应慢时会再读一次；焦点不在文字上时，改从鼠标所在的位置读取。

## 4.0.0-beta.12

-   **ComputerUse 换上新的操控内核**（[computer_use/](src-tauri/src/engine/computer_use)）：
    -   对话、Agent、Bots 和例行任务都知道自己能操作电脑，需要时直接调用；对话里开始前征得一次同意，Agent 按你选的权限档位执行，只读档不允许操控。
    -   一次看清屏幕画面和全部控件，一轮连做几步，做完不必再看就直接收尾；「打开某个应用」「切换到某个窗口」和常用快捷键不经模型立即执行。
    -   点击按控件编号或画面位置换算到真实屏幕，多显示器和缩放下都对得上；记得已经做过什么，画面没变化就换做法（[protocol.rs](src-tauri/src/engine/computer_use/protocol.rs)、[planner.rs](src-tauri/src/engine/computer_use/planner.rs)）。
    -   你自己动鼠标键盘时它先让开，停手后接着做；删除、发送、付款这类操作先问你；银行、密码管理器和你列入黑名单的窗口不会截给模型看（[safety.rs](src-tauri/src/engine/computer_use/safety.rs)）。
    -   遇到以管理员身份运行的窗口，直接说明 Windows 不允许操作它，以及可以怎么办。
    -   能按名字打开开始菜单里的应用（[apps.rs](src-tauri/src/win/apps.rs)）。
    -   原来停在「演练」档的设置升级时改为「自动执行，危险操作先问」，想只看打算可以随时在 Skydive 条上切到 Guide。
-   **Skydive 发出指令就动手**（[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)、[skydive_bar.rs](src-tauri/src/win/skydive_bar.rs)）：修复第一次切到操控模式时整个程序卡死的问题；执行时变成云朵，实时写着正在做什么；点那行字可以补充一句，随时能停下；它要你确认或回答时，问题显示在条的下方。对话和 Agent 调用 ComputerUse 时也显示同样的云朵。
-   **思考动画**（[Thinking.tsx](src/shared/agent/Thinking.tsx)）：大窗口和小窗用同一个，小球左右张望，文字依次起伏，超过 5 秒显示已用时间。
-   **大窗口每条回答下面有了复制、重新回答和「⋯」**（[AnswerBar.tsx](src/shared/agent/AnswerBar.tsx)）：接着这段问、读出来、标星、存入记忆本、存入随手记、以后少提这类；下方列出可以接着问的问题。Bots 的对话同样适用。
-   **划词菜单和翻译小窗重做**（[SelectionApp.tsx](src/selection/SelectionApp.tsx)）：和两个窗口同一套设计；翻译、解释在同一张卡片上切换，换语言在原处选，高度跟着内容走，两种结果都能继续追问。
-   **小球周围的界面重做**（[CapsuleApp.tsx](src/capsule/CapsuleApp.tsx)、[VoiceIsland.tsx](src/capsule/VoiceIsland.tsx)）：右键菜单里直接选运行模式和停靠的角落；等你同意的事写全内容，配「同意」「拒绝」；菜单、提示、快捷动作和语音气泡跟随深浅主题。
-   **小窗**：顶栏的固定按钮排在页面按钮左边，出现和消失时其他按钮位置不变；新对话页的今日提示去掉外框，和页面融为一体。

## 4.0.0-beta.11

-   **大窗口和小窗一起重做，用同一套设计**（[app.css](src/styles/app.css)、[panel.css](src/styles/panel.css)）：
    -   从窗口、面板、输入框到按钮用同一套同心圆角和连续曲率；配色统一为中性画布、`1px` 细线和单一蓝色强调，深浅两套外观各自校准。
    -   次要操作收进行尾的「⋯」和右键菜单，指到那一行或用键盘走到时出现；详情和不常用的设置收成一行，行上写着现在的值，点一下原地展开。等你同意、等你回答、出错和没做完的事一直显示在原处。
-   **大窗口**（[workspace/](src/workspace)）：
    -   顶栏直达首页、对话、规划、项目、Bots、生态，右上角是搜索、设置和新对话；`Ctrl+K` 搜索对话、Bot、项目和命令，`Ctrl+N` 开新对话，`Ctrl+,` 打开设置。
    -   首页把今天的日程排成时间轴，下方是待办、最近对话、Bots 和今天用过的程序；规划页是随窗口撑满的整周视图，说一句就能加日程、待办、提醒和例行任务。
-   **小窗**（[panel/](src/panel)、[overlay.rs](src-tauri/src/win/overlay.rs)）：
    -   打开先看到今天最该留心的几件事；Today、随手记、日程、记忆本、最近对话和设置收在左上角的菜单里，`Ctrl+K` 直接搜或者直接问。
    -   Today 一屏看完：问候、日期与农历、天气和空气、今天的一句话，接着是安排、逐小时天气、新闻、历史上的今天和一言；「全部」「详情」原地展开，提醒、待办和习惯直接勾掉；新闻或历史取不到时写明并可以重试，「历史上的今天」有了备用来源（[TodayPage.tsx](src/panel/pages/TodayPage.tsx)、[today.rs](src-tauri/src/engine/today.rs)）。
    -   怎么回答、用哪档模型、想多深合在输入框的一个菜单里；看一眼屏幕、说一句、实时转录和命令收在「＋」里。
    -   实时转录在小窗收起后继续记，再打开还在原处；听不了时写明原因。
    -   窗口改为实底，圆角和外框由界面自己画。
-   **对话与 Bots 连续不断**（[live.ts](src/workspace/chat/live.ts)、[timeline.ts](src/workspace/chat/timeline.ts)）：
    -   切到别的页面再回来，打开的对话、正在进行的回答和等你同意的操作都在原处；回答按发生的顺序显示每一步，结束时画面保持稳定。
    -   Agent 等你同意或回答时，两个窗口里随时打开那段对话都能答复；你在看别的对话时，小窗顶部会提示并带你过去，大窗口的首页和对话列表标出是哪一段（[agent.rs](src-tauri/src/engine/agent.rs)）。
    -   几段对话同时在回答时，小窗只显示打开着的那一段。
    -   停下 Agent 后，大小窗口和 Bots 同时显示为已停下。
    -   小窗收起再打开，停在收起前的那段对话，新开的和翻出来的旧对话都一样（[state.rs](src-tauri/src/state.rs)）。
    -   一处改动，两个窗口马上都能看到：日程、提醒、待办、例行任务、记忆，以及对话的置顶、改名和删除（[ipc.ts](src/shared/ipc.ts)、[events.rs](src-tauri/src/events.rs)）。
    -   删除对话时，里面正在做的事先停下；还有没做完的任务会在确认时写明，到期自动清理会留下这样的对话（[db.rs](src-tauri/src/storage/db.rs)）。
    -   在项目页说一句，就开一段归在这个项目里的对话；输入框的「＋」里可以带上屏幕画面和最近看到的内容。
-   **设置分成 8 个分区，改了就生效；接口地址、密钥和模型填好后一起保存**（[settings/](src/workspace/settings)）：
    -   模型与计费、感知与隐私、语音、Agents 与权限、日历与同步、划词菜单、快捷键、通用；每个分区先放最常改的几项。
    -   操控桌面的模型自动借用主接口的地址和密钥，连接测试与实际运行用同一套设置（[computer_use/mod.rs](src-tauri/src/engine/computer_use/mod.rs)）；移除了对运行没有影响的并发数和每分钟请求数两项。
-   **内置浏览器**（[browser/](src/workspace/browser)、[browser.rs](src-tauri/src/engine/browser.rs)）：
    -   对话和 Bot 旁边都能打开：Agent 或 Bot 用到网页时，大窗口停在它的那段对话旁，要你同意的按钮就在网页边上；在别处点开链接会直接带到网页前。
    -   修复大窗口第一次由网页带出来时可能卡死的问题；收起大窗口或浏览器面板后再打开，网页仍在原处。
    -   网页区与面板同心圆角，跟随面板拖宽、缩放和让位；地址栏认得本机地址和端口。
    -   Agent 要点按钮或填表时，确认条写明它所在的网页；「Agent 正在用」只出现在它自己的标签上。
    -   标题栏和网页跟随软件选定的外观（[window_coordinator.rs](src-tauri/src/win/window_coordinator.rs)）。
-   **用量页**（[token/](src/workspace/token)、[chat_turn.rs](src-tauri/src/engine/chat_turn.rs)）：热力图按天铺满并标出日期，同一厂商的模型用深浅区分，会话图表铺满整栏；对话的用量按实际模型记账并计入花费，缓存写入和推理 Token 一并统计。
-   **内置技能包**（[skills.rs](src-tauri/src/storage/skills.rs)、[migrations.rs](src-tauri/src/storage/migrations.rs)）：推荐工具与 Agent 实际拥有的工具一致，已安装的内置技能包在升级时自动更新。
-   **前端按页面拆分**（[shared/](src/shared)）：两个窗口每页一个文件或目录；菜单、面板、搜索框这些控件，以及日程、待办、提醒、例行任务、记忆和 Agent 消息的逻辑只有一份，两个窗口共用。

## 4.0.0-beta.10

-   **Skydive UseAPI 与流式传输修复**（[UseApiSettings.tsx](src/panel/tabs/UseApiSettings.tsx)、[computer_use/mod.rs](src-tauri/src/engine/computer_use/mod.rs)）：
    -   在设置中填写操控档模型或密钥时自动启用 `UseAPI`，且未单独配置独立通道时自动回退主会话模型，不再阻断 Skydive 启动。
    -   为 `call_planner_endpoint` 接入实时流式思考增量回调（`glimpse://agent-computer-use` 与 `ControlRunSnapshot.message`），修复规划阶段无流式进度的问题。
-   **大窗对话每轮小球与工具/正文间距对齐**（[ChatModule.tsx](src/workspace/ChatModule.tsx)）：
    -   按助手回合聚合渲染工具卡片与正文，恢复每轮左侧 `20px` 小球头像（`AssistantAvatar`），并将工具与正文间距统一为与小窗一致的 `space-y-1.5`。
-   **导航重构与设置页精简**（[WorkspaceApp.tsx](src/workspace/WorkspaceApp.tsx)、[SettingsTab.tsx](src/panel/tabs/SettingsTab.tsx)）：
    -   侧栏「知识」更名为「项目」并直达项目视图；「记忆本与知识库」迁入「生态」二级页签。
    -   设置页整合重构为 7 个清晰分区（将权限矩阵收拢至「Agents 与权限」、将划词菜单收拢至「连接与划词」）。
-   **快捷键注册韧性增强**（[main.rs](src-tauri/src/main.rs)、[SettingsTab.tsx](src/panel/tabs/SettingsTab.tsx)）：
    -   全局快捷键改为逐项独立注册，单个热键被系统占用时不再回滚已保存配置或阻塞其他热键，并支持 `Backspace` / `Delete` 一键清空绑定。
-   **Bots 自由群聊（GrokBot 式多 Bot 对话）**（[BotsView.tsx](src/workspace/BotsView.tsx)、[TeamView.tsx](src/workspace/TeamView.tsx)）：
    -   在 Bots 房间与侧栏新增「发起群聊」入口，支持自由拉取多个 Bot 进入同一群聊并用 `@handle` 接力讨论。
-   **`WebSearch` 检索准确度修复**（[agent_tools.rs](src-tauri/src/engine/agent_tools.rs)）：
    -   优先使用 Bing RSS（带中文语言头）并修复 DuckDuckGo HTML 按结果块绑定摘要及过滤广告链接，消除结果错位与偏差。

## 4.0.0-beta.9

-   **划词框 UI 重做**（[SelectionApp.tsx](src/selection/SelectionApp.tsx)、[selection_menu.rs](src-tauri/src/win/selection_menu.rs)）：
    -   重构悬浮胶囊条与翻译/解释结果卡片：采用 60-30-10 纯扁平发丝线风格、中间细竖分割线、引用条左强调线与更舒适的留白及动效反馈。
-   **Skydive 语音识别字幕与输入框发送修复**（[voice_live.rs](src-tauri/src/engine/voice_live.rs)、[ipc.ts](src/shared/ipc.ts)、[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)）：
    -   Skydive 语音识别内容通过独立事件 `glimpse://skydive-voice` 实时展示在 Skydive 胶囊下方（不触碰左下角悬浮球）。
    -   修复 Skydive 输入框右侧发送按钮点击无响应的问题，并在发生错误（如未开启 UseAPI）时在胶囊下方直接给出清晰提示。
-   **内置 `ComputerUse` 工具直连会话模型**（[computer_use/mod.rs](src-tauri/src/engine/computer_use/mod.rs)）：
    -   Agent / Bots / 例行任务调用内置 `ComputerUse` 工具时直接使用当前会话主模型执行，不再要求单独启用 `UseAPI`（独立 `UseAPI` 通道专供 Skydive 常驻操控使用）。

## 4.0.0-beta.8

-   **Skydive 前端全面同步 `next3.html`**：
    -   完整保留原版 HTML 到 [skydive-next3.html](public/skydive-next3.html)（含 OS 模拟卡片/笔记打字与拖动、纯文字/胶囊/引线/划掉/计分/区间尺/矢量图批注、极简主义最小加加速度离巢指针与微音效），由 [SkydiveDemo.tsx](src/skydive/SkydiveDemo.tsx) 原样呈现。
    -   [SkydiveOrbCanvas.tsx](src/skydive/SkydiveOrbCanvas.tsx) 升级为 `next3.html` 极坐标傅里叶亚像素 SDF 云朵渲染器（`92px` 画布、`R0 = 32.71`、静态/说话双色平滑融合、零色带边界、精准脚本提取指针轮廓 `OFFICIAL_CURSOR_REL_CENTER`）。
    -   [SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx) 同步校准为 `34px` 胶囊高度、`-19px` 云朵咬合重叠与 4 点波形；输入框键入文本时自动将语音键切换为发送键。

## 4.0.0-beta.7

-   **Skydive 云朵尺寸、交互与动效完善**（[SkydiveOrbCanvas.tsx](src/skydive/SkydiveOrbCanvas.tsx)、[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)、[SkydiveDemo.tsx](src/skydive/SkydiveDemo.tsx)）：
    -   云朵尺寸与物理弹簧参数同步升级为 `164px` 画布 / `46px` 半径基准（悬浮监听窗渲染 `128px`），补齐 `Spring` 果冻形变与离巢/归巢回弹、抗色带微噪点纹理、嵌入式凹槽与 Web Demo 离巢批注/流式 Callout/音效动画。
    -   Skydive 输入框输入文本时，右侧语音按钮自动切换为发送按钮；各状态（待命、监听、运行中）均提供可点击关闭的 `×` 按钮。
-   **无边框浮窗彻底去标题栏与关闭修复**（[overlay.rs](src-tauri/src/win/overlay.rs)、[skydive_bar.rs](src-tauri/src/win/skydive_bar.rs)、[selection_menu.rs](src-tauri/src/win/selection_menu.rs)）：
    -   抽出 `strip_native_frame` 统一剥离 `WS_CAPTION | WS_THICKFRAME | WS_SYSMENU` 等原生边框样式并触发 `SWP_FRAMECHANGED`，彻底解决划词窗与 Skydive 窗口顶部出现系统标题栏及 `×` 关闭失效的问题。
-   **Skydive 与 Glimpse 语音完全隔离及并行打断**（[commands.rs](src-tauri/src/commands.rs)、[voice_live.rs](src-tauri/src/engine/voice_live.rs)、[computer_use/mod.rs](src-tauri/src/engine/computer_use/mod.rs)）：
    -   进入 Skydive 时自动暂停 Glimpse 自有语音会话与双工监听；Skydive 运行期间屏蔽左下角悬浮球语音识别与状态浮层推送，使两者保持独立。
    -   Glimpse 语音与 Skydive 均支持并行式打断：新语音/文字指令下达时旧任务继续运行，仅在明确停止指令或点击停止/`×` 时终止。
-   **快捷键保存持久化与单键注册修复**（[main.rs](src-tauri/src/main.rs)、[SettingsTab.tsx](src/panel/tabs/SettingsTab.tsx)、[config.rs](src-tauri/src/storage/config.rs)）：
    -   修复 `Mouse4`/`RightAlt` 等单键触发器导致全局快捷键注册回滚的问题，并在保存后同步拉取并刷新前后端配置基准。

## 4.0.0-beta.6

-   **Skydive 液态玻璃云朵指针前端升级**（[SkydiveOrbCanvas.tsx](src/skydive/SkydiveOrbCanvas.tsx)、[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)、[SkydiveDemo.tsx](src/skydive/SkydiveDemo.tsx)）：
    -   1:1 移植 6 瓣液态玻璃云朵 Canvas 渲染器：几何圆角 6 瓣轮廓、动态扫掠光源、双频率轨道焦散光斑、多层内倒角高光、双层玻璃折射细边与嵌入式磨砂深灰指针（支持弹出凹槽态与呼吸动效）。
    -   胶囊条同步校准为 `#363636` 实底胶囊与 `#ECECEE` 停止圆钮，内置 `Guide / Drive` 快捷切换。
-   **Skydive & ComputerUse Harness 全面升级**：
    -   **实时采集与推流控制**（[capture.rs](src-tauri/src/win/capture.rs)）：接入 Windows `DXGI Desktop Duplication`（自动降级 GDI `BitBlt`）与 20 FPS 本地环形缓冲 `start_control_ring`；新增灰度缩略图帧差门控、单帧 `<= 190 KB` 自适应压缩与光标周边高分局部 `Crop & Zoom`。
    -   **全双工传输与混合坐标定位**（[transport.rs](src-tauri/src/engine/computer_use/transport.rs)、[protocol.rs](src-tauri/src/engine/computer_use/protocol.rs)、[mod.rs](src-tauri/src/engine/computer_use/mod.rs)）：新增 `WebRTC / WebSocket / HTTP` 最新帧丢弃过期语义传输层；支持 `0..1000` 归一化坐标校准（含多显示器负坐标偏移）、`UIA` 控件中心自动吸附及简单点击关闭冗长推理标志。
    -   **异步调度、Epoch 打断与本地硬熔断**（[computer_input.rs](src-tauri/src/win/computer_input.rs)、[input_monitor.rs](src-tauri/src/win/input_monitor.rs)）：新增单调递增 `ACTIVE_EPOCH` 打断状态机、点击密集区 `4px` 光标微移防遮挡、大幅快速晃动鼠标急停检测（`MouseShakeDetector`）及锁屏/UAC/密码管理器进程黑屏暂停保护。

## 4.0.0-beta.5

-   **彻底消除 Skydive 与划词浮窗的意外系统外框并修复关闭按钮**（[skydive_bar.rs](src-tauri/src/win/skydive_bar.rs)、[selection_menu.rs](src-tauri/src/win/selection_menu.rs)、[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)）：
    -   为 `skydive` 与 `selection` 无边框透明窗口显式启用 `.shadow(false)`，并移除 `build()` 之后修改 `GWL_STYLE` 与触发 `SWP_FRAMECHANGED` 的逻辑，保留 `tao` 原生无边框 DWM 合成（仅配置 `GWL_EXSTYLE` 置顶与工具窗属性），彻底消除 Windows 经典浅蓝标题栏与白边遮挡顶部 `×` 按钮的问题。
    -   为 Skydive 右上角 `×` 按钮补齐 `onMouseDown` 冒泡阻断，避免点击关闭误触发窗口拖拽。

## 4.0.0-beta.4

-   **应用全新 Skydive 前端与 1:1 云朵指针图标**（[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)、[SkydiveDemo.tsx](src/skydive/SkydiveDemo.tsx)）：
    -   **高精度重绘 `SkydiveCloudMascot`**：以 6 瓣有机重叠圆构造云朵主体并配垂直天蓝渐变与 `feGaussianBlur` 内发光乳白磨砂边缘，中心嵌入左上角圆角粗体深灰指针箭头与柔和呼吸动画。
    -   **三态胶囊比例与配色精校**：统一 `#363636` 深灰圆角胶囊、细微描边与 `#EBEBEB` 停止圆钮，精准还原 `Control computer`（带右上角圆形 `×` 角标）、`Listening`（上方悬浮云朵指针）与 `Talk or type`（四点动态波形）三态体验，并保留在非 Tauri 浏览器环境下直接打开交互式 Web Demo。

## 4.0.0-beta.3

-   **彻底修复快捷键保存与组合键捕获**（[SettingsTab.tsx](src/panel/tabs/SettingsTab.tsx)、[config.rs](src-tauri/src/storage/config.rs)）：
    -   快捷键录入改用物理键码 `e.code`（`Key*` / `Digit*` / `F*` / 方向与标点键），消除中文输入法、`AltGraph` 与 `Shift` 组合导致的 `"Process"` / `"Dead"` 键值问题。
    -   改用函数式状态更新 `setCfg(prev => ...)`，保存时不再将已修改或清空的快捷键静默回落成 `DEFAULT_HOTKEYS` 默认值；全局热键保存失败时直接将具体冲突原因透传展示在快捷键面板中。
-   **重构 Skydive 悬浮控制栏外观**（[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)、[skydive_bar.rs](src-tauri/src/win/skydive_bar.rs)）：
    -   严格按简洁胶囊形态重构三态交互：待命态为深灰圆角胶囊 `Control computer` + 麦克风图标 + 右上角圆形 `×` 关闭角标；语音监听态顶部展示浅蓝云朵指针 SVG 并配 `Listening` + 白底方形停止按钮；运行态展示 `Talk or type` + 动态四点指示器 + 白底停止按钮；待审批时下方紧凑弹出 Confirm Pill。
-   **修复划词菜单弹出稳定性并升级浮窗 UI**（[input_monitor.rs](src-tauri/src/win/input_monitor.rs)、[selection_menu.rs](src-tauri/src/win/selection_menu.rs)、[SelectionApp.tsx](src/selection/SelectionApp.tsx)）：
    -   将拖拽判定阈值收细至 `6px`、放宽双击高 DPI 容差至 `14px`、滚轮误关闭阈值提升至 `240`；在鼠标抬起后增加 `55ms` 选区提交缓冲，并在 `Ctrl+C` 剪贴板兜底轮询中增加至多 `240ms` 等待与一次自动补发，解决浏览器与 Electron 应用常发性不弹出问题。
    -   将划词菜单重构为精致圆角胶囊浮条（`164×38`）及阴影分层结果卡片。

## 4.0.0-beta.2

-   **窗口管理全面深度优化**（[window_coordinator.rs](src-tauri/src/win/window_coordinator.rs)、[overlay.rs](src-tauri/src/win/overlay.rs)、[skydive_bar.rs](src-tauri/src/win/skydive_bar.rs)、[selection_menu.rs](src-tauri/src/win/selection_menu.rs)、[state.rs](src-tauri/src/state.rs)、[main.rs](src-tauri/src/main.rs)、[PanelApp.tsx](src/panel/PanelApp.tsx)）：
    -   **修复大窗口最大化与多显示器 DPI 尺寸/位置恢复**：修正 Windows 最大化窗口 `(-8, -8)` 坐标在 `reachable` 判定中被误判为越界的问题；持久化最近非最大化尺寸避免取消最大化后撑满屏幕；`restore_geometry` 调整为「先定位目标监视器，再按监视器工作区钳制并设置尺寸，最后恢复最大化」，消除跨 DPI 缩放异常；`show()` 失败时自动重建恢复。
    -   **修复小窗与浮窗关闭/退出卡死**：托盘与快捷键切换小窗同步校验实际可见性；小窗失焦关闭检测排除由小窗自身弹出的原生模态框（`is_owned_modal_foreground`）；点击小窗关闭按钮立即触发 `closePanel`；`skydive` 与 `selection` 浮窗拦截 `CloseRequested` 转为安全隐藏；应用退出前执行 `shutdown_cleanup` 统一保存几何并释放所有隐藏窗口与子视图，避免阻塞退出。
    -   **修复小窗与浮窗越界**：`position_panel_above_capsule` 与 `ensure_panel_on_screen` 按当前监视器工作区动态钳制最大宽高，防止高 DPI 或小屏设备下小窗高度超出屏幕。
-   **对齐小窗 `+` 菜单与底栏胶囊高度，收口操控入口**（[ChatTab.tsx](src/panel/tabs/ChatTab.tsx)、[ChatModule.tsx](src/workspace/ChatModule.tsx)、[QuickPalette.tsx](src/panel/QuickPalette.tsx)、[WorkspaceApp.tsx](src/workspace/WorkspaceApp.tsx)）：
    -   小窗 `+` 菜单中「附带当前屏幕」与「交给后台深度分析」统一内边距与图标对齐；底栏左侧「对话 / Agents / 语音」状态胶囊高度统一为 `h-7`（28px），与 `+` 按钮及右侧控件完全齐平。
    -   对话模式栏及命令面板仅保留「对话（快速）/ Agents / 语音」，桌面操控能力继续作为内置 `ComputerUse` 工具集成在 Agent、Bots、Team 与例行任务中。

## 4.0.0-beta.1

-   **统一 `openSkydive` 高速操控内核（MIT）与云地混合路由**（[computer_use/](src-tauri/src/engine/computer_use/mod.rs)、[protocol.rs](src-tauri/src/engine/computer_use/protocol.rs)）：
    -   **单核双形态底座**：基于开源项目 `openSkydive`（MIT 协议，保留署名与原生 Windows 边界实现于 [THIRD_PARTY_NOTICES.md](src-tauri/THIRD_PARTY_NOTICES.md)）升级为批量 `sequence` 动作执行 + UIA 快速匹配 + 差异帧采集管线，支持「纯云端 UseAPI」「纯本地模型」「混合模式（本地快执行 + 云端规划）」三种路由策略，在本地模型超时（`>6s`）或连续未命中（`>=2` 次）时自动升级到云端 UseAPI。
    -   **计费与预算联动**：全部操控视觉与规划调用统一记入 `ledger::source::COMPUTER_USE` 分桶，继续遵循 `/budget` 与 UseAPI 单任务花费及步数上限。
-   **形态一：Skydive 常驻桌面操控模式与四模式正式闭合**（[skydive_bar.rs](src-tauri/src/win/skydive_bar.rs)、[SkydiveBarApp.tsx](src/skydive/SkydiveBarApp.tsx)）：
    -   **全端解锁四模式**：大小窗口、大/小窗 `Ctrl+K` 命令面板正式开放「快速 / 深度 / 语音 / 操控」四模式切换，大窗「设置 → 快捷键」新增可自定义的操控模式全局热键（默认 `Alt+Shift+C`）。
    -   **顶部 Skydive 悬浮控制栏**：`WS_EX_TOOLWINDOW | WS_EX_TOPMOST` + `WDA_EXCLUDEFROMCAPTURE` 对截图与扫屏隐身，集成拖拽把手、内联指令框、全双工 AEC 语音麦克风开关、三档安全执行策略切换（`Dry-Run 预览` / `安全确认` / `自动执行`）、Confirm Pill 审批条、暂停/接管、`Esc×2` 急停与可折叠实时步骤/脱敏审计抽屉。
    -   **边说边控实时打断**（[voice_live.rs](src-tauri/src/engine/voice_live.rs)）：在操控模式下自动将全双工语音识别指令即时转入 `steer_from_voice`（包含口头急停「停止 / 别动 / 取消」直达硬急停），并播报简短语音执行反馈。
-   **形态二：内置 `ComputerUse` 工具（非常驻按需拉起）**（[agent_tools.rs](src-tauri/src/engine/agent_tools.rs)、[agent.rs](src-tauri/src/engine/agent.rs)、[assistant.rs](src-tauri/src/engine/assistant.rs)）：
    -   正式注册 `ComputerUse`（`goal` / `dry_run` / `max_steps`）开放给深度模式 Agent、Bots、Agent Team 队员与例行任务调用。平时零驻留开销，仅在执行桌面 GUI 子目标时拉起并在结束时经 `EphemeralCleanupGuard` 立即释放视觉采集与钩子资源。
    -   **权限联动与实时进度**：严格遵守五档权限（`ReadOnly` 模式拒绝实时点击输入并仅允许 `dry_run: true`；`Plan`/`Default` 先确认；`Auto`/`Turbo` 受硬安全护栏约束），对话流与 Bots 面板实时展示可折叠步骤进度条与急停入口（[agentUi.tsx](src/panel/tabs/agentUi.tsx)）。
-   **脱敏操控审计日志与历史回看**（[audit.rs](src-tauri/src/engine/computer_use/audit.rs)、[ChatModule.tsx](src/workspace/ChatModule.tsx)）：
    -   SQLite `control_audit_logs` 记录每一步耗时、动作类型、坐标、目标窗口/进程、推理引擎与安全档位，自动对 `password` / 密码框等敏感输入执行脱敏标记；支持在大窗对话顶栏及 `ComputerUse` 工具卡中折叠回看。

## 3.14.0-beta.1

-   **Windows 全局鼠标划词菜单与无侵入取词**：
    -   **精准手势识别**：复用 [input_monitor.rs](src-tauri/src/win/input_monitor.rs) Raw Input 鼠标监听，仅在左键拖拽超过阈值或双击/三击选词抬起时触发，普通单击不弹出；支持「直接划词」与「按住修饰键（Alt / Ctrl / Shift）划词」切换，默认跳过 Glimpse 自身、全屏游戏/视频与密码管理器进程。
    -   **UIA 优先与剪贴板保护兜底**（[ui_text.rs](src-tauri/src/win/ui_text.rs)、[selection_menu.rs](src-tauri/src/win/selection_menu.rs)）：优先通过 UI Automation `TextPattern::GetSelection` 读取选区文本；对不支持 UIA 选区的应用自动保存原剪贴板多格式快照、`SendInput` 发送 `Ctrl+C` 取词后立即还原原剪贴板，未取得非空文本则静默收起。
    -   **`WS_EX_NOACTIVATE` 无焦点浮窗**：独立轻量浮窗（[selection.html](selection.html)、[SelectionApp.tsx](src/selection/SelectionApp.tsx)）贴近指针显示并按多显示器与 DPI 工作区防溢出校正，配置 `WDA_EXCLUDEFROMCAPTURE` 避免被后台扫屏抓拍，点击外部 / 按 `Esc` / 大幅滚轮滚动 / 切换窗口自动收起（点击「固定」后保持常驻）。
-   **划词「翻译 / 解释」与混合翻译引擎**：
    -   **Google → Microsoft 翻译回退链**（[translate.rs](src-tauri/src/engine/translate.rs)）：默认 3.8s 短超时并支持代理/直连自动回退，Google 不可用时无缝切换 Microsoft 翻译并标注来源徽标；自动识别纯中文 ↔ 英文智能互译，支持顶部一键切换目标语言与复制。
    -   **AI 轻量模型流式翻译与解释**：翻译结果窗右下角固定提供「AI 翻译」按钮（标记 `AI 轻量`，支持重新生成），「解释」卡片流式适配术语/代码/报错/长难句，支持「复制」与携带上下文「继续追问」，相关用量统一记入 `ledger::source::SELECTION` 并展示于 Token 面板。
-   **大窗「划词菜单」设置页**（[SelectionMenuSettings.tsx](src/panel/tabs/SelectionMenuSettings.tsx)、[config.rs](src-tauri/src/storage/config.rs)）：提供全局开关、触发方式与修饰键、默认目标语言与引擎优先级、双引擎连通性测试、全屏静默及应用进程黑名单管理。

## 3.13.3-beta.1

-   **外部日历与待办双向连接器（Google / Outlook / iCloud）**：保留只读 iCal 订阅兼容性，新增 `sync_accounts.rs`（SQLite `sync_accounts`、`sync_mappings`、`sync_cached_items` 及 Windows DPAPI 凭证加密）与 `engine/sync_connectors/` 模块。
    -   **Google（Calendar v3 + Tasks v1）与 Outlook / Microsoft 365（Microsoft Graph Calendar + To Do）**：支持 OAuth 2.0 PKCE 本机回环回调授权（`http://127.0.0.1:<port>/callback`）与 Refresh Token 自动续期，实现日历/清单的读取、添加、编辑、完成/重开与删除双向同步。
    -   **Apple iCloud / 标准 CalDAV**：支持 Apple ID + App 专用密码接入 `https://caldav.icloud.com`（及 Nextcloud / Fastmail 等标准 CalDAV 服务），`VEVENT` 写入携带 `If-Match` ETag 乐观锁防覆盖；自动探测 `VTODO` 能力并在遇到 Apple 新版 iCloud 协议拒绝时明确提示限制与降级策略。
    -   **同步控制台（设置 → 连接）**：支持勾选需同步的日历/待办清单、设置 Agent 默认写入目标（本地 / Google / Outlook / iCloud）、查看最近同步时间与离线重试状态、手动「立即同步」及断开清理；外部日程与待办同步展示至日程与随手记视图。
-   **Agent / Chat / Bots / 例行任务双向日历与待办工具**：升级 [assistant.rs](src-tauri/src/engine/assistant.rs) 的 `Calendar` 与 `Todo` 工具 schema 与执行路径，新增 `source`（`local` / `google` / `outlook` / `icloud`，未传时按默认目标路由）与 `list_id` 参数，支持云端增删改查并推送实时刷新事件。
-   **类 MCP 与能力域三态 CRUD 权限矩阵（设置 → 权限）**：
    -   **严格隔离铁律**：文件系统（`Read` / `List` / `Glob` / `Search` / `Edit` / `Write`）与终端命令（`Command`）继续完整沿用原有五档权限模式（Plan / 只读 / 默认 / Auto / Turbo），互不混用。
    -   **三态矩阵与 Bot 权限交集**：覆盖本地与云端日历/待办、随手记/习惯/倒数日、记忆本与项目记忆、知识库、例行任务与成品、内置浏览器四大操作列（读取 / 添加 / 编辑 / 删除）的 `allow` / `ask` / `deny` 三态控制，并支持按整行/整列一键切换、外部 MCP 服务按 CRUD 分类批量策略及按 Bot 权限上限取严交集（`deny` > `ask` > `allow`）。

## 3.13.2-beta.1

-   **开源 SkyDive 复刻内核接入**：新增 `src-tauri/src/engine/computer_use/`（`protocol.rs`、`safety.rs`、`mod.rs`）及 `src-tauri/THIRD_PARTY_NOTICES.md`（保留 MIT/Apache 协议署名），复用声明式规划/决策协议、8 类动作原语（`click`、`double_click`、`drag`、`type`、`key_combo`、`scroll`、`focus_window`、`wait`）与循环引擎；底层视觉采集、Windows 键鼠注入（`win/computer_input.rs`）与窗口控制全部由 Glimpse 自有 Rust `win/` 层承接。支持通过 `UseAPI` 同时驱动云端 API 与本地推理模型，并提供本地 UI Automation 控件坐标快速匹配的分层路由。
-   **桌面操控硬安全护栏**：
    -   **全局硬急停（`Esc+Esc`）**：在 `win/input_monitor.rs` 注册 1 秒内双击 `Esc` 全局监听，触发即毫秒级终止操控循环并释放全部修饰键与鼠标按键；Raw Input 监听未就绪时禁止进入实操模式。
    -   **人工优先接管**：通过 `RAWINPUTHEADER.hDevice` 区分物理输入与程序注入，检测到用户物理移动鼠标或敲击键盘时自动暂停并交还控制权。
    -   **Dry-Run 预览模式**：`win/overlay.rs` 新增可穿透透明 GDI 高亮描框与动作标签浮层（`show_dry_run_preview`），默认安全演练不注入键鼠事件。
    -   **高危确认与隐私黑名单**：`safety.rs` 结合前后台进程名、窗口标题黑名单及 UI 控件文本，在密码管理器/支付窗口直接拒绝，在终端命令（复用 `command_guard`）、删除、发送外部消息等高危动作强制等待用户确认。
-   **全站设计语言与 Token 页统一**：集中整合并扩展 [global.css](src/styles/global.css) 的主题与状态 Design Tokens（画布/表面/浮层/细边框/品牌与状态色/圆角变量），将 [TokenView.tsx](src/workspace/TokenView.tsx)、[UsageDashboard.tsx](src/workspace/token/UsageDashboard.tsx)、[SessionsDashboard.tsx](src/workspace/token/SessionsDashboard.tsx) 与 [theme.ts](src/workspace/token/theme.ts) 完全对齐 `.ui-seg`、`.ui-input`、`.win-btn`、`font-mono-num` 与 `1px` 扁平边框风格，保留全部图表与会话钻取功能且零毛玻璃。

## 3.13.1-beta.2

-   **精简小窗输入栏 `+` 菜单**：将「对话 / Agents / 语音」模式切换、默认开启的「附带当前屏幕」开关与「交给后台深度分析」收进输入栏左侧 `+` 弹出菜单，底栏仅保留当前模式标识、模型/思考菜单、听写与发送按钮。
-   **精简聊天内模型档位文案**：将聊天输入框、思考菜单与状态栏中的「快速档 / 轻量档 / 深度档」统一精简为「快速 / 轻量 / 深度」。
-   **修复小窗侧栏「设置」文字对齐**：移除外层额外容器并直接复用 `.drawer-item` 统一间距，使「设置」文字与上方导航项左边缘对齐。
-   **彻底修复全局快捷键保存与恢复默认**：修正默认热键为 `Alt+Space` / `Ctrl+Shift+H` 并纳入 `Alt+Shift+Space` / `Alt+Shift+G` 系统保留冲突校验；输入栏支持直接按下组合键录入；前后端统一校验、规范化并在系统注册失败时原子回滚；统一底栏「保存」与页内「保存并应用全部快捷键」。
-   **版本更新行布局调整**：将当前版本号移至左侧描述信息，右侧将小字「版本列表」链接紧邻「检查更新」按钮排列。

## 3.13.1-beta.1

-   **低延迟差异帧与 UI 控件坐标树**：`win/capture.rs` 新增差异块检测与轻量缩放编码（`capture_control_frame`），静态画面自动跳过编码上传并记录采集耗时；`win/ui_text.rs` 新增 `read_ui_elements`，导出按钮、输入框、链接等可交互控件的名称、角色与坐标框。
-   **通用本地模型管理中心**：新增 `engine/model_manager.rs`（硬件内存/显存探测、语音与视觉/操控模型目录、纯 Rust FIPS 180-4 SHA-256 校验、Ollama / llama.cpp / vLLM 端点探测）并在「设置 → 模型」提供「本地模型与推理服务」卡片。
-   **悬浮球 1:1 跟手拖动与全边缘适配**：拖动时通过 `GetCursorPos` + 直接 `SetWindowPos` 与鼠标物理位置实时锁定，消除帧间滞后；停靠任一边缘时，展开弧形菜单、右键菜单、气泡与语音岛自动朝向屏幕内侧，展开期间球体坐标保持固定。
-   **模型档位并入思考菜单**：大小窗输入框的「快速档 / 深度档」并入「思考」菜单顶部，后台扫屏摘要由模型通过 `ScreenScans` 只读工具按需调用，保持输入底栏简洁。
-   **「操控档模型」内联平铺**：在「设置 → 模型 → 多模态 Provider 与密钥」中与轻量、深度、语音档采用统一的 2×2 输入框排版，按需点击「独立通道设置」平铺展开 Endpoint、DPAPI 密钥、并发/RPM、预算上限与本地服务配置。
-   **备份支持删除与设置区精简**：备份列表每行支持二次确认删除；设置侧栏「外观」分区保留主题与版本更新，「版本列表」以小号链接置于「检查更新」旁。
-   **界面控件与细节统一**：将下拉选择、开关与数字输入全部统一为自研 `CustomSelect`、`Switch` 与 `NumberInput`；工作台页内切换升级为下划线标签栏；会话列表操作按钮移至右下角并改为轻量悬浮图标；补齐抽屉滑入、淡入与悬停微动效（适配 `prefers-reduced-motion`）。

## 3.13.0-beta.4

-   **`UseAPI` 收口进主 API 配置框**：移除独立的巨型 `UseAPI` 卡片，将「操控档模型（UseAPI · 独立通道）」折叠内嵌进「设置 → 模型 → 多模态 Provider 与密钥」框内，保持独立 DPAPI 密钥、并发/RPM、预算上限与连通性测试完整解耦。
-   **解耦模式与模型档位（输入框自由组合）**：大小窗恢复 `对话` / `Agents` / `语音` 模式栏，并在输入框内新增独立的 **`快速档 / 深度档`** 切换器（调用 `api.setModelTier`），任意模式均可自由搭配快速或深度模型档位。
-   **修复输入框焦点框不贴边**：将全局 `:focus-visible` 蓝框限制在按钮/链接/标签等控件上，移除内部 `<input>` / `<textarea>` / `<select>` 的浮动直角蓝框，消除圆角输入框内的悬浮矩形错位。
-   **修复快捷键保存与系统重注册失效**：`ShortcutsSection` 合并为单一「保存并应用全部快捷键」按钮，一次性提交全局热键与语音热键；`save_config` 注册失败时回滚 `rt.config` 与磁盘避免配置与系统实际热键脱节。
-   **移除语音设置里重复的「快捷键与位置」分组**：统一由「快捷键」页管理全部热键。
-   **悬浮小球支持自由贴边停靠**：拖动小球松手时不再强行吸附到 4 个固定角点，改为吸附到**最近屏幕边缘的任意位置**（持久化 `orb_anchor` 边缘与 `orb_edge_pos` 比例偏移），兼容历史四角锚点。

## 3.13.0-beta.3

-   **更新检查与版本列表抽屉重构**：即使已检测到新版本，「检查更新」按钮仍常驻可再次点击；移除行内直接「更新到 x.x.x」按钮，改为弹出多版本抽屉（`list_update_releases`），自动展开最新版本的更新说明，并支持手动展开/收起任意版本说明；开启预览版更新源时，每个版本均明确标注 **`B测试版`** 或 **`正式版`**，支持直接按版本触发安装或查看 GitHub Release。

## 3.13.0-beta.2

-   **修复预览版更新开关缺失与保存重置问题**：补齐 `SettingsTab.tsx` 的 `configKey()` 与 `persist()` 中缺失的 `update_channel` 字段（此前点击保存会静默重置回 `stable`）；在「设置 → 外观与备份」新增独立「更新」分组与显式的「开启预览版更新」开关按钮（切换即落盘并自动立即检查更新），`Ctrl+K` 新增「更新与预览版通道」直达入口。

## 3.13.0-beta.1

-   **Token 统计页配色对齐 Glimpse**：将 `src/workspace/token/theme.ts` 的深/浅主题背景、卡片、分隔线、焦点蓝（`#2563eb` / `#3b82f6`）、五类 Token 与热力图色阶调整为 Glimpse 纸面灰/深炭 + 克莱因蓝体系，完整保留全部图表、热力图、会话钻取组件与交互功能。
-   **四模式统一状态与路由抽象**：新增一等枚举 `InteractionMode`（`fast` 快速 / `deep` 深度 / `voice` 语音 / `control` 操控预留），通过 `sessions.interaction_mode` 迁移无损兼容旧 `agent` 字段；大小窗模式栏统一接入 `set_interaction_mode` 与 `glimpse://interaction-mode` 实时同步，`control` 默认隐藏、仅在调试开关开启时标记「开发中」。
-   **独立 `UseAPI` 配置通道**：`AppConfig` 新增完全解耦的 `use_api` 配置节（支持 `cloud` 独立 Endpoint/协议/模型/Windows DPAPI 加密 Key/并发/RPM 与 `local` 本地服务地址/模型 ID），并在大窗「设置 → 模型」新增「操控模式（UseAPI）」独立配置卡及 `test_use_api_connection` 连通性测试。
-   **`computer_use` 账本分桶与安全预算**：`storage/ledger.rs` 与前端 `SOURCE_LABEL` 新增 `computer_use`（操控模式）独立统计分桶；`llm/quota.rs` 新增 `check_computer_use_budget` 单任务步数/花费上限保护。
-   **精简大窗侧栏**：左侧导航由 12 个按钮收口为 7 个（`首页` / `对话` / `规划` / `知识` / `Bots` / `生态` + 底部 `设置`），通过页面顶部标签栏无损切换 `日程/待办`、`记忆本与知识库/项目`、`技能与 MCP/常开节点/Token 统计`，彻底避免侧栏溢出与底部重叠。

## 3.12.2-beta.3

-   **OTA 更新源切换（正式版 / 预览版）**：在 `AppConfig`、`Settings → 外观与自测` 新增 `update_channel` 设置项；选择「预览版」时检查 GitHub `releases` 列表并按 SemVer 预发布规则抓取最高非草稿版本（含 Pre-release），选择「正式版」保持读取 `releases/latest`；切换后立即保存并重置更新状态提示。
-   **悬浮小球支持拖拽吸附到任意屏幕角落**：按住小球拖动超过 6px 可自由拖动窗口并在松手时自动吸附到最近的四角（左上 / 右上 / 左下 / 右下），位置持久化至 `orb_anchor`；小窗展开位置、弧形快捷菜单、右键菜单、提示气泡与语音岛全部自动镜像适配四角方向；右键菜单「打开设置」同步改为直达大窗设置页。

## 3.12.2-beta.2

-   **修复打开大窗死锁与小窗窗口管理崩坏**：将 `open_workspace_settings` 与 `open_panel_settings` 改为异步命令（`async fn`），避免在 Windows 主线程 IPC 回调内建窗导致 WebView2 事件循环死锁（大窗打不开、小窗卡死无法关闭）；托盘与手动扫屏缺密钥跳转也改为异步唤起大窗设置页；`window_coordinator::open_workspace` 增加 `BUILD_LOCK` 防止并发竞态建窗，并在建窗/显示后派发 handoff 事件；小窗增加 `CloseRequested` 保护，改为隐藏回收而非销毁窗口。
-   **精简小窗设置入口**：移除小窗右上角的设置按钮，统一保留左侧抽屉栏入口；侧栏文案精简为「设置」并在右侧添加线性外链跳转 SVG 图标（`ExternalLinkIcon`）。
-   **更新器支持 SemVer 预发布比较**：`updater::parse_version` 正确比较 `x.x.x-beta.x` 预发布版本（`3.12.2-beta.2` > `3.12.2-beta.1` < `3.12.2`）。

## 3.12.2-beta.1

-   **Token 统计页移植 `agent-hud-open`（真实数据驱动）**：直接移植开源项目 `agent-hud-open` 的统计页布局与图表实现（保留原视觉风格，实底深/浅主题），数据源完整对接 Glimpse 本地 `storage/ledger.rs` 与 `storage/history.rs`。新增「用量」页（5 格 KPI + Fritsch-Carlson Sparkline、按天热力图与四项指标/7×24 小时热力图切换、DPR 自适应 Canvas 五类堆叠柱状图、可点击筛选的模型占比环形图、按模型/用途明细与 CSV 导出）和「会话」页（按日期折叠会话列表、每轮新增 Token/费用切换、冷缓存与上下文压缩标记、上下文窗口趋势曲线与调用明细表）。
-   **后台静默扫屏摘要管线与统一读取接口**：每次通过隐私黑名单检查的扫屏（提醒、闲聊、静默、拦截）将极短结构化摘要写入 SQLite 环形保留表（保留最近 50 条或 24 小时），无实质画面变化时零 Token 跳过或去重；暴露 Tauri 命令 `get_recent_screen_scans` 并在 `engine::assistant` 注册只读工具 `ScreenScans`（对 Chat、Agents、Bots 与例行任务统一开放）。对话输入栏新增「附带最近扫屏摘要」开关，摘要严格注入第 4 层会话层（尾条用户消息），不改动前 3 层提示词缓存前缀。
-   **整体打磨与文档同步**：补齐全局 `:focus-visible` 焦点环与导航/按钮 `aria-label`、长对话 `content-visibility: auto` 与 80 条分片加载、实底三步首次使用引导（`OnboardingOverlay`，可在 `Ctrl+K` 重新打开）、`storage/migrations.rs` 多步旧库升级与幂等回归测试，并全面同步 `README.md`、`README_ch.md`、`ROADMAP.md` 与 `CLAUDE.md`。

## 3.12.1

-   **全局视觉红线清理**：彻底移除所有 `backdrop-filter` / `backdrop-blur` 毛玻璃样式，浮层与 Tooltip 统一改用实底深灰背景与 `1px` 低对比细边框，Token 图表 Tooltip 增加边缘与标题避让。
-   **Bots 前端与状态根治**：按助手回合（Turn）聚合渲染工具调用与正文，单轮仅显示一次 Bot Logo 并过滤空文本杜绝孤立头像；消除流式结束与落库竞态导致的重复回复和重复工具卡；修复长对话时底部输入框被挤出视口的问题；Bot 新建例行任务自动继承当前会话 `bot_id` 并实时刷新右侧例行列表；剥离左侧列表预览中的原始 ```` ```tool ```` 协议块，恢复 `@Lead` 深浅主题一致的黑色圆球外观并收口移除小窗重复的 `TeamSettings`。
-   **大窗口宽屏重构**：对话左侧会话列表新增「全部 / 手动对话 / 后台闲聊」筛选并在「全部」下默认折叠自动扫屏闲聊会话，移除新对话页中央重复蓝球；日程与待办/随手记改用宽屏双栏布局，默认折叠「替你留心」放至右侧次栏。
-   **小窗滚动修复、设置迁入大窗与统一快捷键管理**：修复小窗滚动容器缺失 `min-h-0` 导致的裁切与无法滚动问题；小窗移除内嵌设置页签，点击设置直接通过窗口协调器唤起/前置大窗直达设置页；大窗设置新增独立「快捷键」分区，统一管理全局与语音热键，支持实时冲突检测与一键恢复默认。

## 3.12.0

-   **技能包（Skill Packs · Bot 与 Agent 通用）**：新增可复用技能包管理与数据库存储（内置代码审查流程、周报汇总、根因排查与修复、深度调研简报 4 个起手技能），每个技能包打包「流程提示词 + 推荐工具 + 输出模板」；支持一键安装到全局 Agent 或任意指定 Bot 同事（编辑 Bot 时亦可直接勾选），并在运行时自动注入分层提示词的 `skills` 层与 Bot 角色上下文。
-   **MCP 管理界面（浏览、安装、启停、调用记录）**：大窗口左侧新增「生态」模块，集成完整 MCP 管理台——支持分类浏览内置常用 MCP 目录并填参/加密存环境变量一键安装，也支持粘贴 JSON 或命令接入；支持单个服务启停、停止进程、重启拉取工具、移除与单工具权限策略调整；新增持久化 MCP 调用记录（自动脱敏参数与输出摘要、记录耗时与成功状态，支持按服务筛选与清空）。
-   **导入导出升级（技能包 / Bot 配置 / 项目模板）**：模板包升级至 v2（向后兼容 v1），支持任意组合导出或导入技能包、Bot 同事配置（连同已安装技能绑定）、项目模板与例行任务，同时支持单个技能包独立导出 JSON；导出自动剥离本机路径与疑似密钥，导入自动跳过同名项并汇总导入报告。

## 3.11.0

-   **实时语音对话升级（可随时打断、边说边回）**：全双工实时语音新增流式回复序列号中断（`REPLY_SEQ`）与双讲打断保护，用户开口打断或点击「打断」时立即停止当前 TTS 播报并取消尚未念出的流式回复，保留打断首音节无缝进入新一轮对话；大窗口左侧栏与 `Ctrl+K` 命令面板同步新增「语音」入口与顶部实时对话状态条。
-   **本地声学回声消除（AEC）**：新增纯 Rust 16 kHz 实时声学回声消除引擎（自适应 NLMS 滤波 + 声学时延估计 + 双讲检测），TTS 外放音频按播放进度实时注入远端参考缓冲，外放时滤除扬声器回声与残响尾巴，避免把自己的声音当成用户输入；同步支持双路会议转写时屏蔽扬声器串音，并在「设置 → 语音」提供回声消除开关。
-   **会议纪要区分说话人与自动拆待办**：系统音频会议转写新增纯 Rust 声纹聚类（基频 F0 + 频谱倾斜 + 共振峰能量带），自动将多位参会者区分为「说话人 1」「说话人 2」……，实时转录界面支持点击任意说话人名称行内重命名（同步应用于整场纪要）；生成会议纪要时按说话人归类发言要点，并自动解析待办清单与截止日期写入「待办 → 会议」分组（自动去重）。

## 3.10.0

-   **轻量 Linux 24/7 常开节点（`glimpse-node`）**：新增零 GUI 依赖的轻量 Rust 节点服务与 `systemd` 模板，可部署在常开的 Linux 机器 / NAS / 树莓派上；电脑关机或睡眠期间，派发的 Bot 任务、定时例行任务与网页盯梢照常 24/7 运行（网页无变化时零 token 静默跳过，有变化自动总结留存）。
-   **大窗口「节点」面板与任务派发/回流**：大窗口左侧新增「节点」入口，实时查看常开节点在线状态、主机名、运行时长、托管任务/盯梢数与备份占用；支持选择 Bot 同事直接派活给节点，已完成的结果自动或一键同步回本机对话历史与成品库。
-   **本机备份自动异地同步**：本机新建备份或后台轮询时，自动将最新数据库与配置快照（gzip 打包）同步一份到常开节点留存（节点自动保留最近 10 份），同时支持一键手动触发备份同步。
-   **局域网 / Tailscale 网络边界**：节点端与桌面端双向强制校验只走局域网私有 IP（RFC1918 / `.local` / `.lan`）、Tailscale（`100.64.0.0/10` / `*.ts.net` / `fd7a:...`）或回环地址，硬拒绝绑定 `0.0.0.0` 或连接公网端口，全部 API 经 Bearer Token 常量时间鉴权。

## 3.9.0

-   **原生工具调用直通**：OpenAI 兼容接口、Claude 与 Gemini 的原生函数调用直接以结构化 `tool_calls` / `tool_use` / `functionCall` 与对应 `tool_result` / `functionResponse` 往返直通，不再绕回 markdown 文本块，解析更稳、省 token；遇到不支持原生 tools 的网关自动无感降级。
-   **提示词四层拼装与缓存复用**：Agent 系统提示词按变化频率分为「系统（全局静态）→ 项目（环境、AGENTS.md、项目说明）→ 技能（Skills 与 MCP 工具）→ 会话（记忆与隔离状态）」四层；Claude 自动在稳定层边界放置 `cache_control` 断点，OpenAI / Gemini 共享最长字节一致前缀。
-   **并行 Git Worktree 隔离与自动合并**：可写 Agent 运行在 Git 仓库时自动分配独立 worktree（`<repo>/.git/glimpse-worktrees/agent-*`）和临时分支，多 Agent 与团队队员并行改代码互不打架；完成后自动序列化 squash 合并回主工作区并清理，若遇冲突则保持主工作区无损并保留隔离分支供检查。
-   **单次运行预算上限与断点续跑**：支持在设置或通过 `/budget 50k` / `/budget $0.5` 为每次运行设定 Token 或美元花费上限，运行中实时显示步数、消耗与隔离分支；达到上限或程序意外重启后自动保存断点（含 worktree 状态），在大窗口首页与对话页一键「接着跑」或「放弃」。

## 3.8.0

-   **内置浏览器实机修整（多显示器 / DPI / 残影）**：大窗口拉伸、切换不同缩放比例显示器或关闭隐藏时同步校正并收起子 WebView 边界，解决窗口拉伸偏移与收起后残影问题；剪藏菜单与历史抽屉展开时自动避让子窗口。
-   **用户与 Agent 标签页隔离**：用户标签与 Agent 专用标签页独立分配（标签栏用 Agent 图标区分），互不抢占页面；完整支持打开、读取、点击确认、用户接管与交还流程。
-   **独立浏览器资料与登录态持久化**：内置浏览器使用独立资料目录（`~/.glimpse/browser-profile`），登录过的网站下次仍在，完全不触碰系统浏览器资料。
-   **下载直存项目文件夹并记为成品**：在内置浏览器中下载的文件自动保存到当前聚焦对话所属项目的工作文件夹（无项目时回退到工作区 `downloads/`），下载完成后自动登记为「成品」并在顶部提示。
-   **网页剪藏升级（整页 / 选中 → 知识库 / 随手记）**：支持一键将当前网页整页或选中文本剪藏至本地知识库（Markdown 自动入库索引）或随手记。
-   **网页盯梢**：内置浏览器工具栏支持一键开启每小时网页盯梢；例行任务表单与助手工具新增 `watch_url` 盯梢网址字段，定时拉取网页并比对内容哈希，无实质变化时零 token 静默跳过，有变化时总结变动并提醒。
-   **Agent 看图读页增强**：页面文本稀疏且包含图表/画布/大图时自动提示 Agent 截取视口交给视觉模型读取。

## 3.7.0

-   **知识库检索与索引调试台**：在大窗口「记忆、知识库与工具调试 → 知识库检索台」中可直接试跑检索查询，实时展示命中片段、关键词高亮、来源文件、综合得分、段落字符占比与检索耗时；右侧可展开查看各来源已索引的文件清单与段落数，并支持对单个来源清空重建索引。
-   **MCP 实时日志与单工具试跑台**：在「MCP 调试台」中实时查看各 MCP 服务的运行状态、启动耗时及脱敏后的 stderr 诊断日志，支持一键重启并重新拉取工具；可直接选择任意 MCP 工具，基于其 JSON Schema 自动生成参数模板并试跑，查看原始返回结果与调用耗时。
-   **命令面板直达**：`Ctrl+K` 新增「知识库检索调试台」与「MCP 实时日志与工具试跑台」快捷入口。
-   **修复**：修复内置浏览器「存入知识库」剪藏后未写入独立 `knowledge.db` 来源表的问题。

## 3.6.0

-   **Agent Team 绑定项目**：发起团队任务时可选择绑定一个项目，总管拆解与队员执行将自动继承该项目的工作文件夹、项目说明与项目记忆；也可在大窗口项目详情页一键「发起团队任务」。
-   **团队运行中补充指示与失败重试**：运行中的团队底部新增「补充指示」输入栏，可向全体成员或指定 Bot 实时纠偏；失败的任务卡支持保持原指派、改派任意空闲 Bot 或指定某个 Bot 一键重试（自动重新唤醒下游任务并重新汇总）。
-   **团队交付一键存档与导出**：团队交付报告顶部新增「存为成品」（直接保存进成品库供后续编辑）与「导出 Markdown」。
-   **模板包导入导出**：在项目页与 Bots 页顶栏新增「模板包」，可将 Bot 同事、项目配置与记忆、例行任务规则导出为可移植的 JSON 模板包或从模板包导入（自动剥离本机路径、对疑似密钥脱敏并跳过已有同名项）。

## 3.5.0

-   **内置浏览器多标签与拖拽分栏**：内置浏览器支持多标签页（新建、切换、中键或点关闭、网页新窗口链接自动在新标签打开），左侧分隔线可拖拽自由调节宽度并记住偏好。
-   **书签与最近访问**：支持一键收藏书签（顶部常驻书签栏）与最近访问记录列表，空白标签页可直接从最近访问打开页面。
-   **网页与对话/知识库协同**：工具栏新增「发给对话」（提取当前页正文或选中段落直接填入当前对话输入框）、「存入知识库」（自动剪藏为 Markdown 并建入本地知识库索引）、「复制网址」与「在系统浏览器中打开」。
-   **Agent 浏览器工具增强**：`Browser` 工具新增 `find`（页内关键词查找与定位）、`wait`（等待页面稳定或指定文字出现）、`screenshot`（截取当前视口并结合视觉模型理解画面）以及 `tabs`（列出、新建、切换与关闭标签页）。

## 3.4.0

-   **大窗口完整对话体验**：大窗口对话页支持切换「对话 / Agents」模式、选择 Agent 五档权限（Plan / 只读 / 默认 / Auto / Turbo）与思考深度；支持粘贴或选择图片附件、一键附带当前屏幕，输入 `/` 补全常用命令、输入 `@` 呼叫 Bot 同事。
-   **大窗口 Agent 协作与撤销**：实时展示工具调用、任务清单、运行耗时和审批卡片，运行中支持中途补充指示和独立停止；Plan 模式完成后提供「修改计划 / Auto 执行 / 逐步审批」一键执行条；本轮修改过的文件支持在对话末尾直接撤销。
-   **大窗口会话管理**：左侧对话列表支持置顶、内联重命名与删除，顶栏可直接切换或移出所属项目；用户消息支持悬停编辑重发。
-   **大窗口内置设置页**：导航栏左下角「设置」直接在大窗口内以宽屏两栏打开（模型与单价、感知与隐私、语音、Agents 与项目、连接与知识库、外观与备份），不再跳回小窗。

## 3.3.0

-   **内置浏览器**：大窗口的对话页右侧可以打开浏览器面板（标题栏的地球按钮），有前进、后退、刷新和地址栏，地址栏里输入文字会直接搜索。对话里的链接、小窗里点的链接都在这里打开，不再跳到系统浏览器。
-   **Agent 能用浏览器了**：Agent 可以打开网页、读正文、点按钮、填表单、翻页，你在旁边看着，它点的元素会短暂描出蓝框。点击和填写跟随 Agent 模式：默认模式先问你，Auto / Turbo 直接做，只读模式不做。
-   **随时接管**：Agent 用网页时面板顶部会出现「接管」，点了 Agent 就停下等你；你操作完点「交还给 Agent」它再继续。
-   **自研控件**：日程和待办里的日期改成月历选择，时间可以直接输入（如 930、21.30）或从列表里选；设置里的数字框带自己的加减按钮；小窗和大窗口的右键菜单换成 Glimpse 自己的（剪切、复制、粘贴、全选）。

## 3.2.0

-   **Agent Team**：在 Bots → 团队任务 里给团队一个目标，总管把它拆成任务卡放到共享任务板，空闲的 Bot 自己领卡并行去做，过程中可以互相留言；任务板做完后由总管写交付说明。任务板分「待领取 / 进行中 / 完成」三列，点卡片能打开那个 Bot 的对话看它干活或接手。
-   **提问卡片**：缺关键信息时，助手和 Agent 会弹出带选项的问题（可单选、多选，也可以自己写），你回答后它接着做。
-   **交给 Glimpse 建项目**：在大窗口的项目页说说想做什么，Glimpse 先问清楚，再一次建好项目名称、文件夹、项目说明和项目记忆，这段对话也会归进新项目；建错了可以在卡片上撤销。
-   **大窗口首页**：今天的日程、待办（可直接勾掉）、在干活的 Bot 和团队、等你确认的事、最近对话，一屏看完。
-   **大窗口新模块**：日程、待办与随手记、记忆本与知识库，和小窗用的是同一套页面。
-   **Ctrl+K 命令面板**：搜操作、页面、Bot、项目和对话（包括对话内容），也能把输入的话直接发给 Glimpse。

## 3.1.1

-   **会动的 Bot 头像**：每个 Bot 是一个带眼睛的形状，用动作表现状态：空闲时眨眼、四处看，在想时变成三个点，工作中有彩色环绕，等你确认时冒出蓝点，卡住了变成「!」，做完了眨眼。可选 8 种形状、12 种颜色，总管默认是黑色圆球。动画引擎来自 [bloub](https://github.com/jeremy-prt/bloub)（MIT）。
-   **新对话首页**：问候语和输入框放在页面中间，下面有开场建议、最近的对话，还能一键交给某个 Bot。
-   **大窗口细节**：导航栏顶部换成 Glimpse 小球；Token 页的用途选择换成自研下拉框。

## 3.1.0

-   **Better24*7 改名 Bots**：每个 Bot 有自己的对话，实时显示空闲、在想、工作中、等你确认、卡住了、做完了。在 Bot 的页面里可以直接派活、中途插话、停止和批准操作。
-   **例行任务和成品归到 Bot**：例行任务可以交给某个 Bot，运行时带上它的职责；在 Bot 的侧栏里新建例行任务、把现有的交给它，查看它做出的成品。
-   **Bot 头像**：每个 Bot 可选形状和颜色，状态写在头像的动作上。
-   **大窗口改版**：左侧换成图标导航，各模块顶栏统一；新对话有开场建议，项目页带标题和摘要。

## 3.0.3

-   **双击打开大窗口**：双击托盘图标或角落小球都会打开 Glimpse Studio 大窗口。托盘双击不再出现打不开、程序卡住的情况。
-   **扫一眼换了入口**：在小球右键菜单的第一项选「扫一眼」，或按 `Alt+Shift+G`；悬停小球弹出的按钮里也还有「扫一眼」。

## 3.0.2

-   **修复点「展开到大窗口」后整个程序卡死**：在小窗里点「展开到大窗口」时，大窗口打不开，小窗也关不掉、拖不动。现在会正常打开大窗口。

## 3.0.1

-   **小窗能正常关掉了**：小窗开着时点托盘图标会把它关上，不会关上又马上弹回来。
-   **点小球直达对应会话**：小球旁边显示提示时点它，会直接打开这条提示所说的那段对话（主动洞察、闲聊、提醒、例行任务结果、交给 Agent 的事）。
-   **内置模型单价**：DeepSeek V4.1 Flash、DeepSeek V4 Pro、SWE-2 Flash、SWE-2.1、Claude Fable 5.2 开箱就能算花费，按厂商官网标价（DeepSeek 按高峰价，非高峰时段为一半）。在 设置 → 单价 里内置价格显示为灰色，点铅笔可以改成自己的价格。
-   **大窗口的同事并入 Better24*7**：左边是工作台（例行任务、成品、待你确认、今日脉搏）和按名字排的同事名单，顶部一行显示进行中、待你确认和今天完成的数量，点哪一项右边就显示它。

## 3.0.0

-   **Glimpse Studio 大窗口正式上线**：双击托盘图标、按 `Alt+Shift+Space`，或点小窗顶栏的「展开到大窗口」打开。大窗口包含 对话、项目、Better24*7、同事、Token 五个模块。
-   **对话**：按天分组的对话列表，支持搜索（`Ctrl+K`）；可以并排打开两段对话，一边跑长任务一边查资料，两边的回复同时流式显示，互不打断。
-   **展开到大窗口**：在小窗里点「展开到大窗口」，大窗口直接打开当前对话；没固定的小窗会自动收起。
-   **托盘**：单击仍然开关小窗，双击打开大窗口。

## 2.9.1

-   **大窗口预览新增三个模块**：
    -   **项目**：左边项目列表，右边编辑项目说明、文件夹和项目记忆，并列出项目里的对话。
    -   **Better24*7**：例行任务、成品、待你确认的事，以及今日脉搏和最近的扫屏判断。
    -   **同事**：查看和编辑 Agent 同事。
-   在大窗口里点开对话会在小窗里打开，方便接着聊。

## 2.9.0

-   **自动备份**：对话、记忆和设置会在新版本升级数据库前、以及每周自动备份到 `~/.glimpse/backups`，保留最近 8 份。
-   **一键恢复**：在 设置 → 感知 → 备份 里可以立即备份，或选一份恢复；恢复会重启 Glimpse，恢复前的数据也会另存一份，随时能再换回来。

## 2.8.0

-   **大窗口（预览）**：托盘菜单新增「打开大窗口（预览）」，打开 Glimpse Studio。大窗口用到时才创建，关掉只是隐藏，闲置 10 分钟后自动释放内存；大小和位置会记住，原来的显示器不在时自动挪回可见屏幕。
-   **Token 面板**：大窗口里看今天、7 天或 30 天的 token 用量，可按用途筛选，有总量、花费、调用次数、缓存命中率、按小时或按天的柱状图、按模型和按用途的明细，并能导出 CSV。

## 2.7.0

-   **听懂思考停顿**：说到「嗯……那个」、句尾停在逗号或「和」上时，语音会多等一会儿再结束这句话，不再把想到一半的话截断。
-   **听晨报**：说「念一下今天的晨报」或「听晨报」，Glimpse 会念出今天的天气、今天的提醒、等你确认的事和三条头条新闻。
-   **会议纪要**：实时转录底栏新增「存为纪要」，把转录整理成摘要、已拍板、待办和未决问题，存进 日程 → 成品。

## 2.6.0

-   **项目**：在对话里输入 `/project 项目名`，把这段对话归进项目（没有就新建）；`/project -` 移出，`/project` 列出全部项目。历史列表会标出每段对话所属的项目。
-   **项目说明与项目记忆**：项目里的对话和 Agent 都会用上项目说明和项目记忆；在项目里记下的事（Agent 的「记住」或自动提炼的记忆）只留在项目里，不会混进个人记忆本。保密项目可以关掉「用上个人记忆本」，完全隔离。
-   **项目文件夹**：给项目指定文件夹后，项目里的 Agent 在这个文件夹里工作。
-   在 设置 → Agents → 项目 里新建、编辑、归档或删除项目（删除项目不删对话），查看和增删项目记忆。

## 2.5.0

-   **Agent 同事**：内置 4 位常驻同事——@Lead 总管（深度模型）、@Scout 调研员（轻量模型，只读）、@Builder 工程师（深度模型，Auto）、@Critic 审查员（深度模型，只读），也可以在 设置 → Agents → 同事 里添加文案、翻译、运维等新同事，或修改他们的职责、模型和权限上限。
-   **点名与接力**：在 Agents 模式里用 `@称呼` 开头就由这位同事来做，权限取他的上限和你当前模式里更严的那个。同事回复的最后一行写「@另一位 要做的事」，会在同一段对话里接着交给那位；连续接力 6 次，或 @Critic 打回 2 次后，会停下来请你拍板。
-   输入 `/team` 查看全部同事。

## 2.4.0

-   **多个 Agent 同时干活**：每段对话各有自己的 Agent。一段对话里的任务还在跑时，去开新对话或在别的对话里再交代一个任务，原来的会继续做完；只有在同一段对话里重新下达任务才会替换掉它。
-   **停止只停当前这段**：对话页的停止按钮只停正在看的这段对话里的 Agent。
-   **审批跳回对的对话**：后台 Agent 等你批准时，点小球直接打开等待批准的那段对话；历史列表里正在运行的对话标着「Agent 运行中」。

## 2.3.0

-   **用电池时省电**：笔记本拔掉电源时，后台扫屏的间隔拉长到三倍；电量低于 20% 暂停后台扫屏，插上电自动恢复。可在 设置 → 感知 里关掉。
-   **活动脉搏**：你在用电脑时，每 15 秒记一次前台是哪个应用（只看窗口，不截图）；离开、锁屏、闭眼和隐私黑名单里的窗口不记，保留 31 天。输入 `/pulse` 查看今天各应用的使用时长。
-   **扫屏判断记录**：每次后台扫屏的结论（提醒、闲聊、安静、想说但忍住了及原因）都会留下，输入 `/scans` 查看最近 10 次，方便判断哪个应用该加进隐私黑名单。
-   **待你确认**：任何对话里等你确认的修改（比如例行任务想改的日程）会排在对话首页「今天」的第一行，点开直接进入那段对话。

## 2.2.0

-   **盯着文件夹的例行任务**：重复方式选「有新文件时」并选一个文件夹（比如下载目录），新来的 PDF、Office 或文本文件会连同内容交给 Glimpse 处理，例如提三条要点、找出截止日期。点「现在运行一次」用文件夹里最新的 3 个文件试跑。
-   **成品**（日程 → 成品）：例行任务写出的较长结果（600 字以上，如周报初稿、新文档要点）会单独存在这里，可以修改、导出成 Markdown 文件，或打开当时的对话。
-   **周末**重复：只在周六、周日运行。
-   **7 个例行任务模板**：工作日晨报、周末轻简报、收工复盘、会前资料包、新文档要点、临期待办提醒、周五周报初稿；已有例行任务时，从列表下方的「从模板添加」选用。

## 2.1.0

-   **本地 Token 账本**：每次调用按用途（对话、Agent、扫屏、语音、例行任务、整理）记下新输入、缓存写、缓存命中、推理、输出五类 token，按本地午夜起算的 15 分钟分桶汇总；明细保留 31 天，更早的按月合并。数据只留在本机。
-   **`/cost` 升级**：显示五类明细、缓存命中率、花费（美元和人民币）、按这两小时的速度何时用完今天的额度，以及按模型、按用途的分布。
-   **单价**（设置 → 模型）：按模型名或 `claude-*` 这样的前缀填每百万 token 的价格，设汇率，导出近 31 天的调用明细（CSV）。
-   **多套模型配置**：把当前的 Provider、地址、模型和密钥存成「主力深度」「日常省钱」「公司中转」这样的配置，在 设置 → 模型 顶部一键切换。
-   Gemini 的思考 token 现在计入输出用量。

## 2.0.6

-   **长时间运行更稳**：Agent 的撤销记录改为保留最近 10 段对话、每段最近 20 轮；复用的系统提示词和已查过的外部工具也设了上限。Glimpse 连续开很多天，占用的内存不再越涨越多。

## 2.0.5

-   **多窗口同步有序**：待办、日程和对话的更新通知带上递增序号和来源窗口，各窗口只应用比已处理更新的通知，不会被迟到的旧通知覆盖。

## 2.0.4

-   **数据库按版本顺序升级**：升级时先把数据写回主文件，再逐步执行表结构变更；每一步单独提交并记下版本号，中途中断下次会从断点接着升级，旧数据原样保留。

## 2.0.3

-   **Plan 一键执行**：Plan 模式写完计划就停下，输入框上方出现「修改计划 / Auto 执行 / 执行 · 逐步审批」，在同一段对话里接着做。
-   **Agent 及时收尾**：回复已经给出最终结论、清单里也没有剩下的步骤时，直接结束这一轮，不再反复催它调用工具。
-   **同因止损**：同一个工具因为同一个原因连续失败 2 次，Agent 会被要求换思路，或者说明卡在哪里，不再一遍遍微调重试。
-   **对话转 Agent 不重复查**：对话里申请进入 Agents 模式时，会把已经查明的结论和相关文件一并交给 Agent。
-   **锁屏不扫屏**：锁屏和登录界面在前台时，后台扫屏直接跳过。

## 2.0.2

-   **后台扫屏省流**（设置 → 感知，默认打开）：后台扫屏遇到代码编辑器、终端和文档时读窗口文字，不发截图；其他窗口的截图缩小到 1024 像素宽再发。你主动提问时照常发清晰截图。
-   **外部工具按需展开**：接入的 MCP 工具超过 15 个时，请求里只带用到的工具和一个 ToolSearch，其余工具在提示词里只列名字；查过的工具在这段对话里一直可用。
-   **按 Token 估算压缩**：汉字按约 1 token、英文和代码按 3 到 4 个字符 1 token 估算，对话到约 4.8 万 token 时折叠成摘要；摘要交给轻量模型来写。`/context` 也改为显示估算的 token。

## 2.0.1

-   **Today 默认不再自动弹出**：新装和升级的用户每天第一次打开面板都不再自动显示 Today；想要的话在 设置 → 感知 → Today 打开，之后一直有效。顶栏日历按钮、`/today` 和 `Ctrl+K` 照常可用。
-   **确认卡片 24 小时过期**：超过 24 小时还没确认的修改不再执行，避免按过时的内容改动日程、待办或记忆。
-   **MCP 启动进度**：首次用 `npx` / `uvx` 启动的服务会显示已等待的时间和它最新输出的一行，下载慢时看得到进展。
-   **日历订阅更快恢复**：订阅失败后按 1、2、4、8、16 分钟重试，再回到每 30 分钟一次。
-   **日程撞车提示**：时间重叠的日程会标出和哪一项重叠。
-   **细节**：复制后的对勾保留 2.5 秒（连续复制重新计时）；回答正文减少行尾孤字；阴影改用深炭色。

## 2.0.0

-   **对话直接办事**：对话、Agents 和语音可以查日程、建会议、记待办、设提醒、改记忆；新建的直接生效并带撤销，修改和删除先弹确认卡片。工具调用以卡片实时显示。
-   **日程与日历订阅**：本地日程支持重复和增删改；Google、Outlook、iCloud 日历用 iCal 地址只读订阅，每 30 分钟更新，开始前由小球提醒。
-   **待办**：截止日期、优先级和清单。
-   **例行任务**：到点自动替你做一件事，和上次结果比，有新情况才在角落告诉你；日程页新增「例行」，对话里也能一句话设置、暂停和修改。
-   **知识库**：加入本地文件和文件夹（txt、Markdown、Word、PDF 等）建全文索引，回答时检索；记忆召回改用全文检索，也能查过去的对话。
-   **MCP 连接器**：设置 → 连接 粘贴启动命令或 Claude / Cursor 格式 JSON 即可接入 MCP 服务，每个工具可设为询问、直接执行或关闭。
-   **长对话折叠**：对话过长时先折叠成摘要再回答；接口报上下文过长时自动压缩后重试一次。
-   **扫屏**：不再复述屏幕上一眼就能看到的内容，并能留意其他虚拟桌面。
-   **Agent 更稳**：单轮最多 150 步、子代理最多 30 步，连续三次只说不做就以当前答复结束；流式输出里跨网络分块的汉字不再变成乱码，被截断的工具参数会退回给模型而不是以空参数执行。
-   **提醒**：在周五说「周五 17:00」指当天。

## 1.7.7

-   **语音模型后台持续下载**：点击下载后由独立后台任务执行与跟踪进度，切换设置页签或关闭主面板均不再中断下载；重新打开「设置 → 语音」时自动恢复实时进度显示。

## 1.7.6

-   **朗读音色错行排布与回退链路**：**设置 → 语音** 中的「朗读音色」改为标题+试听按钮与音色分段器上下双行布局；选择云端音色时不可用自动回退「已装本地模型 → 系统音」，选择本地模型时仅使用本地模型并在不可用时回退系统音。
-   **修复 Matcha 本地英文发音与新增 Kokoro 高清版**：为 `tts-matcha-zh-en` 自动配套下载并合并 `lexicon-en-us.txt`（解决 `sherpa-onnx v2.0.3` 下中英混读英文被跳过的问题）；本地朗读目录新增 **Kokoro 高清原版（24kHz · 348 MB）**，并将默认推荐本地音色调整为 **Kokoro 多音色（24kHz · 141 MB）**。
-   **外部 AI 编程 Agent 自动避让**：检测到用户正在使用 Antigravity、Cursor、Windsurf、Claude Code、Codex、Cline 等外部 AI Agent 推进或修复项目时，扫屏不再重复记录同类故障并跳过「重复问题自动交给 Glimpse Agent」。

## 1.7.5

-   **本地离线神经朗读模型**：**设置 → 语音** 新增「本地朗读模型」分组，支持一键按需下载 **Matcha 中英女声**（约 127 MB + 声码器）与 **Kokoro 多音色**（约 141 MB）至模型目录；下载时自动升级本地语音运行时至 TTS 完整版，支持音色切换、闲置 5 分钟自动卸载以及断网时优先回退已装本地模型再回退系统音。
-   **边说边吐字实时上屏**：Silero VAD 接入流式前置增益与唤醒同款灵敏度，缩短播报保护窗并提高局部转写刷新频率至 260ms；唤醒后预加载识别模型并丢弃排队旧帧，按住说话与唤醒开口时即时显示实时转写文字。

## 1.7.4

-   **语音会话历史完整落盘与折叠简答展示**：语音唤醒提问在完成精简短答朗读后，顺序在后台补全并持久化完整回答至同一条助手消息，并通过 `glimpse://session-updated` 与 `glimpse://life-updated` 实时刷新历史与当前会话；在对话视图中默认折叠展示「语音简答」条，点击可展开回看，主正文展示完整回答。

## 1.7.3

-   **微软 Edge 神经语音朗读**：自动朗读升级为 Microsoft Edge Neural TTS（默认 `zh-CN-XiaoxiaoNeural` 晓晓），并在 **设置 → 语音** 提供晓晓、云希、晓伊与系统音切换及试听；离线或异常时自动平滑回退至本地 SAPI。
-   **离线唤醒灵敏度与准确率提升**：后台待机音频流增加去直流与自适应增益（`KwsAgc`），优先加载 `chunk-16` FP32 唤醒模型并提高解码束宽；优化中英文唤醒词编译，支持口语变调与连读吞音变体，并在会话或静音恢复时重置唤醒流状态。
-   **语音交互留在桌面**：语音回答仅在左下角语音岛展示与朗读，点击卡片可主动打开完整对话。

## 1.7.2

-   **语音卡片左下角同心圆角适配**：当小球切换为闲聊气泡形态时，外层语音胶囊与展开卡片的左下角圆角同步过渡为同心小圆角（`11px`），贴合小球左下角轮廓。
-   **双阶段精简语音回答**：语音唤醒提问先由轻量模型流式返回一句 20–45 字口语化短答立即上屏并朗读；后台同步静默生成完整正常回答存入会话记录，不再把长篇正文全量读出。
-   **修复语音回答后小球卡在闲聊态**：语音卡片收起、点开完整对话或朗读结束超时兜底时自动调用 `clear_chatting_visual` 将小球恢复为正常待机态。

## 1.7.1

-   **小球变成语音胶囊**：唤醒后小球向右展开成一条胶囊，跟着声音起伏，右边实时显示说的话；有回答时向上长成卡片，小球留在左下角，显示「正在朗读」。听的时候点小球就是「说完了，发送」。
-   **回答一定会读出来**：回答开头先于识别结果到达时不再漏掉；面板开着但停在其他页时，语音提问会切回对话页发送，并朗读回答。
-   **更容易唤醒**：三档灵敏度整体调高，「均衡」更容易触发。
-   **识别失败说清楚**：本机装了语音运行时就只在本机识别，模型没加载上时直接显示原因并写进 `logs/voice.log`。

## 1.7.0

-   **语音重写**：收音、说完检测（Silero VAD）和识别都在 Glimpse 进程内完成，识别模型常驻内存（闲置 5 分钟后可释放），说话时实时出字。
-   **像 Siri 一样问**：按住 Alt+V 说话、松开发送；轻按一下或说唤醒词，说完停一会儿自动发送。面板关着时，文字和回答显示在小球旁的气泡里，回答会读出来，点气泡打开完整对话；面板开着时直接发进当前对话。
-   **更准**：识别模型换成官方 SenseVoice（之前下载的是粤语微调版，普通话会被当成粤语，也没有标点）；唤醒模型的编码器、解码器固定取同一组；「嘿」「Hey」这类单音节唤醒词不再启用，避免误唤醒；录音先去直流、补增益再识别。
-   **设置 → 语音** 重新整理：说话方式、朗读回答、识别和唤醒模型、模型位置。

## 1.2.1

-   **AI 自动归类与录入修复**：发送结构化录入请求时注入当前本地日期与星期、严格 JSON Schema 与各类型判断规则；支持解析裸 JSON、无标签代码块与多条动作数组，自动规范化中文时间表达（如「明天上午9点」「30分钟后」）并补全编辑 ID；会话数据库保留干净的用户展示文本而不再存长指令，修复首次创建会话时流式回复被重拉覆盖及静默失败问题。

## 1.2.0

-   **随手记 & 生活助手**：新增独立「随手记」页签（`life_notes`、`life_habits`、`life_countdowns`、`life_summaries`、`life_auto_care` SQLite 持久化），集成随手记清单、每日习惯打卡、重要日子倒数、今日小结与后台「替你留心」。
-   **AI 统一解析录入**：随手记（带目标下拉框）、提醒、记忆本底部提交直接跳转 Chat 页交给模型根据场景详细/简略整理返回 JSON 后落库执行；新增 `/note` 命令。
-   **首页一屏融合 & 顶栏快捷入口**：空白首页合并为单张「今天」卡片且一屏不滚动；历史会话入口移至 Chat/Agents 顶栏左上角（并从侧栏移除）；每小时自动检查更新并在左上角提示向上箭头直达「外观与自测」更新按钮。
-   **后台省心联动**：自动提炼记忆、定时扫屏识别约定（`REMIND:`）与本地问题文件（自动拷入工作区副本待确认，不改原文件）同步汇入「替你留心」，支持查看或一键撤销。

## 1.1.1

-   **Vision fallback & prompts**: guide text-only models to trigger window-text fallback reliably and keep replies concise.
-   **Today weather**: fall back between proxied and direct HTTP clients and avoid caching failed weather fetches.
-   **Agent reliability**: pin agent runs to low thinking level, promote continued auto-scan sessions to user history with per-turn scene/title updates, confirm before reverting changes, fix streaming auto-scroll jitter and text overflow, and pass PowerShell commands via `-EncodedCommand` while preserving fenced code inside tool JSON.

## 1.1.0

-   **Today**: the first time you open Glimpse each day, one screen shows the date and lunar date, the weather where you are, a line and a few suggestions written for the day, your reminders, the news, this day in history and a quote. Details open in a drawer from the bottom. Open Today any time from the calendar button above the chat or with `/today`.
-   **Your city**: found from your IP address by default, or picked in Settings → 感知与隐私.
-   **Live data in chat and agents**: ask about the weather (any city), the news, this day in history, exchange rates or a quote, and Glimpse looks it up before answering. Agents get the same lookups as the `Info` tool.

## 1.0.0

The first stable release. It contains everything below; from here on, version numbers follow semantic versioning, and updates install from inside Glimpse (Settings → 外观与自测, or `/update`).

## 0.4.0

-   **See what the agent changed**: expanding an edit shows removed and added lines in red and green; after each run, the files it changed are listed under the answer with line counts and an **Undo** button.
-   **Run bar**: while the agent works, a line above the composer shows what it is doing, how many steps it has taken, and for how long.
-   **Reminders page**: list, add and cancel reminders from the menu.
-   **Today on the home screen**: an empty chat shows your next reminders.
-   **Edit and resend**: hover over your own message to put it back into the composer.

## 0.3.0

-   Check for updates and install them in one click from GitHub Releases.
-   The installed version is shown in Settings.

## 0.2.0

-   Native tool calling for agents, with the text protocol as a fallback.
-   Repeated lines in replies collapse to one.
-   Short final answers; `/detail` writes out the long version without adding it to the context.
-   Token counts shown in millions (M).
-   The chat follows new output only while you are near the bottom, with an eased scroll.

## 0.1.0

-   Screen-aware chat, the Agents mode with five permission modes, reminders, memory and slash commands.
-   All data in `~/.glimpse`; the API key encrypted with Windows DPAPI.
