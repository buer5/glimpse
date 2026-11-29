# Glimpse (glimpse-companion) 交接文档

> 本文档用于在 Claude 额度重置后，将项目无缝交接回 Claude 继续维护与开发。

## 1. 当前版本与仓库状态

- **项目路径**：`D:\project\247agent`
- **远程仓库**：`https://github.com/buer5/glimpse.git`（分支 `main`）
- **当前版本**：`1.1.1`（接手时已将本地领先的 `1.1.0` `fa3c940` 推送至 `origin/main`，随后完成本轮修复并发布 `1.1.1`）
- **目录说明**：`video/` 为独立宣传视频工程，Git 对比与业务代码改动均排除该目录。

## 2. 本轮已完成的问题修复（1.1.1）

> 严格遵守「不修改 UI 布局与视觉，仅修后端、提示词及必要的最小化前端交互」约束。

1. **识图回退与提示词修正**
   - `src-tauri/src/llm/prompts.rs`：在 `PERSONA` 与 `SCAN_PERSONA` 中明确指示：当模型自身无法识图或未收到图片却需要看屏幕时，直接简短回复「无法查看图片」以触发系统抓取窗口文字，不再长篇解释或让用户手动复制。
   - `src-tauri/src/llm/vision_fallback.rs`：扩充 `looks_like_vision_refusal` 拒绝短语覆盖面（识图、视觉、纯文本、看屏幕、no vision 等，检测阈值放宽至 600 字）；修复 `stream_screen_request` 在首段文本已 flush 后仍出现拒绝表述时不回退抓取窗口文字的 bug。
2. **Today 天气读取与缓存修复**
   - `src-tauri/src/engine/today.rs`：`weather()` 先用系统代理客户端请求 Open-Meteo，失败时自动回退直连客户端重试；`ip_place()` 在直连 IP 定位失败时增加代理客户端回退；`brief()` 不再将 `weather: None` 的残缺结果缓存 30 分钟，下次打开 Today 时会自动重试获取天气。
3. **返回字数限制与防屏幕溢出**
   - `src-tauri/src/llm/prompts.rs`：在 `PERSONA` `<style>` 与 `AGENT_PROMPT` `<final_report>` 中约束常规回答及 Agent 最终汇报控制在 300 字以内、精简步骤不刷屏（仍满足 `scan_prompts_stay_lean` 单测限制）。
   - `src/shared/MarkdownView.tsx`、`src/panel/tabs/ChatTab.tsx`：为 Markdown 容器、行内 `code` 与链接补充 `min-w-0 max-w-full`、`[overflow-wrap:anywhere]`、`break-all`，并为消息列表补充 `overflow-x-hidden`，防止超长无空格文本/URL 撑出屏幕。
4. **Agent 固定最低档思考等级**
   - `src-tauri/src/engine/agent.rs`：`run_loop` 调用 `stream_completion_tools` 时固定传入 `Some(ThinkingLevel::Low)`（不改动任何模型 ID 字符串）。
5. **Agent 撤销改动增加确认弹窗**
   - `src/panel/tabs/agentUi.tsx`：`ChangesCard` 点击「撤销」时先通过 `@tauri-apps/plugin-dialog` 的 `confirm()` 弹窗二次确认，避免误触直接覆盖文件。
6. **模型输出自动滚动抽风修复**
   - `src/panel/tabs/ChatTab.tsx`：流式输出期间（`streaming === true`）且处于跟随状态时，直接同步贴底（`el.scrollTop = el.scrollHeight - el.clientHeight`），不再每个 token 都取消并重启 240ms `requestAnimationFrame` 动画；用户向上滚轮或触摸时立即停止跟随。
7. **Agent / 系统触发会话被吞修复**
   - `src-tauri/src/storage/history.rs`：新增 `sync_session_on_user_turn()`，当用户从系统定时扫描触发（`origin = 'auto'`）的会话继续对话或进入 Agent 模式时，自动将其 `origin` 升格为 `'user'`（使其出现在「历史会话 → 我发起的」中），并根据每轮用户输入调整 `title` 与 `scene_tag`。
   - `src-tauri/src/engine/agent.rs`（`start_agent`）与 `src-tauri/src/commands.rs`（`send_chat_message`）均已接入该同步逻辑。
8. **写入工具与命令工具转义冲突修复**
   - `src-tauri/src/engine/agent_tools.rs`：
     - `parse_tool_blocks` 新增 `find_tool_fence_end()`，查找闭合 ```` ``` ```` 时使用 `matching_brace` 跳过 JSON 字符串字面量内部，避免 `Write` / `Edit` 内容中包含 Markdown 代码块时提前截断。
     - `spawn_shell` 改用 PowerShell `-EncodedCommand`（UTF-16LE Base64）传递命令，消除 Windows 命令行参数对双引号、`$`、反斜杠与换行符的二次转义冲突。

9. **会话中「存入记忆本」支持再次点击取消删除**
   - `src/panel/store.tsx`、`src/panel/tabs/ChatTab.tsx`：记录存入后返回的 `savedMemoryId`，移除按钮 `disabled={m.savedMemory}` 限制；再次点击调用 `api.deleteMemory(savedMemoryId)` 并恢复未存入状态。
10. **历史预览过滤与复制内容清理**
    - `src-tauri/src/storage/history.rs`：`list_sessions` 的预览子查询过滤 `m.role NOT IN ('tool', 'context')`，避免历史列表预览展示内部工具 JSON 或上下文标记。
    - `src/panel/tabs/ChatTab.tsx`：复制助手消息时通过 `displayText(m.content)` 剔除内部 tool 代码块。

## 3. 已验证项

- `cargo test --manifest-path src-tauri/Cargo.toml`：72 passed, 0 failed（3 ignored）。
- `cargo test --manifest-path src-tauri/Cargo.toml live_sources -- --ignored --nocapture`：通过，实测 IP 定位与 Open-Meteo 天气/空气质量接口返回正常。
- `pnpm run build`（`tsc --noEmit && vite build`）：编译与类型检查通过。
- `pnpm tauri build`：通过，已生成安装包 `src-tauri/target/release/bundle/nsis/Glimpse_1.1.1_x64-setup.exe`（4.54 MiB）。

## 4. 接手注意事项

- **Windows Git 权限提示**：若 `git` 报 `dubious ownership`，可使用 `git -c safe.directory=D:/project/247agent ...` 或配置 `safe.directory`。
- **模型字符串约束**：请勿擅自修改配置文件或代码中的模型 ID 字符串。
