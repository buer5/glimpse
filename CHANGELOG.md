# Changelog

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
