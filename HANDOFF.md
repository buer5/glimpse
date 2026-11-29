# Glimpse (glimpse-companion) 交接文档

> 本文档用于在 Claude 额度重置后，将项目无缝交接回 Claude 继续维护与开发。

## 1. 当前版本与仓库状态

- **项目路径**：`D:\project\247agent`
- **远程仓库**：`https://github.com/buer5/glimpse.git`（分支 `main`）
- **当前版本**：`1.2.1`（在 `1.2.0` 基础上修复真模型 AI 自动归类与 JSON 解析/时间规范化/会话展示文本竞态，已完成 `pnpm tauri build` 安装包编译及 GitHub Release 发布）
- **目录说明**：`video/` 为独立宣传视频工程，Git 对比与业务代码改动均排除该目录。

## 2. 1.2.0 新增功能与架构摘要

1. **随手记 & 生活助手（SQLite 持久化）**
   - 后端模块：`src-tauri/src/storage/life.rs`（在 `storage/db.rs` 初始化 `life_notes`、`life_habits`、`life_countdowns`、`life_summaries`、`life_auto_care` 五张表）。
   - 前端页面：`src/panel/tabs/LifeTab.tsx`（单页流布局：`替你留心`、`习惯`、`日子`、`随手记`、`今日小结`），支持底部目标下拉框（自动 / 随手记 / 习惯 / 日子 / 提醒）。
   - Tauri 命令：`get_life_overview`、`add_life_note`、`toggle_life_note`、`clear_done_life_notes`、`delete_life_note`、`convert_note_to_reminder`、`add_habit`、`toggle_habit`、`delete_habit`、`add_countdown`、`delete_countdown`、`dismiss_auto_care`、`generate_evening_summary`，并统一通过 `"glimpse://life-updated"` 事件驱动界面刷新。
2. **AI 统一解析录入（随手记 / 提醒 / 记忆本 → Chat）**
   - `src/panel/store.tsx` 新增 `submitAssistantEntry()`：从「随手记」「提醒」「记忆本」底部提交后跳转至 `Chat` 页交给模型，依据场景（详细/简略）输出结构化 `json` 块后自动落库执行（支持新建与编辑）。
   - 浏览器非 Tauri 预览环境（`src/shared/lifePreview.ts`、`src/shared/mockModel.ts`）提供内置测试假模型与 `420 × 620` 竖向面板预览框，Tauri 桌面端完全走真实模型与 SQLite。
   - 新增 `/note` 斜杠命令（`src/panel/tabs/slashCommands.ts`）。
3. **首页一屏布局、左上角快捷入口与每小时检查更新**
   - `src/panel/tabs/ChatTab.tsx`：空白首页合并为单一「今天」卡片，严格控制在一屏内不滚动。
   - `src/panel/PanelApp.tsx`：历史会话入口移至 Chat/Agents 顶栏左上角，并从侧边抽屉移除；`PanelProvider` 启动及每 1 小时检查一次更新，发现新版时在左上角显示向上箭头，点击跳转「设置 → 外观与自测」并显示「更新到 `<版本>`」按钮（`src/panel/tabs/SettingsTab.tsx`）。
4. **后台省心联动（替你留心）**
   - `src-tauri/src/engine/async_tasks.rs`：自动提炼记忆同步写入 `life_auto_care`（`ref_id` 关联记忆 ID，点「撤销」可连带删除该记忆）。
   - `src-tauri/src/engine/state_machine.rs`：`SCAN_FORMAT` 支持可选 `REMIND:` 自动写入提醒与 `life_auto_care`；扫描发现本地故障文件路径时通过 `note_scan_issue_stage_copy()` 将文件安全拷贝至 `<agent_workspace>/auto/`（不改原文件）供用户在「替你留心」确认并交给 Agent 应用。

## 3. 1.1.1 已保留修复

- 识图回退引导与 `looks_like_vision_refusal` / `stream_screen_request` 修复；
- Today Open-Meteo 天气代理/直连双通道回退及失败不缓存；
- Agent 固定 `ThinkingLevel::Low` 最低思考等级；
- 系统触发（`auto`）会话续聊自动升格为 `user` 并按轮更新场景与标题；
- `parse_tool_blocks` 跳过 JSON 字符串内的闭合代码块 + PowerShell `-EncodedCommand` 无转义冲突执行；
- Agent 撤销改动确认弹窗、流式滚动去抖与防溢出、存入记忆本可再次点击删除。

## 4. 已验证项

- `cargo test --manifest-path src-tauri/Cargo.toml`：73 passed, 0 failed（3 ignored）。
- `pnpm tauri build`（含 `tsc --noEmit && vite build`）：成功构建出 `Glimpse_1.2.0_x64-setup.exe`。

## 5. 接手注意事项

- **Windows Git 权限提示**：若 `git` 报 `dubious ownership`，使用 `git -c safe.directory=D:/project/247agent ...`。
- **模型字符串约束**：请勿擅自修改配置文件或代码中的模型 ID 字符串。
