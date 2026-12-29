/** Every page of the big window. The top bar, the tabs under it and Ctrl+K are drawn from this list. */
export const SECTIONS = [
  { label: "首页", pages: [{ id: "home", label: "首页", keywords: "home 总览 今天" }] },
  { label: "对话", pages: [{ id: "chat", label: "对话", keywords: "chat agents" }] },
  {
    label: "规划",
    pages: [
      { id: "calendar", label: "日程", keywords: "schedule calendar 日历" },
      { id: "todo", label: "待办", keywords: "todo 习惯 日子 随手记 小结" },
      { id: "reminders", label: "提醒", keywords: "reminder" },
      { id: "routines", label: "例行", keywords: "routine 例行任务 定时 盯梢" },
      { id: "artifacts", label: "成品", keywords: "artifact 周报 文档" },
    ],
  },
  { label: "项目", pages: [{ id: "projects", label: "项目", keywords: "project" }] },
  { label: "Bots", pages: [{ id: "bots", label: "Bots", keywords: "bot agent team 团队 同事" }] },
  {
    label: "生态",
    pages: [
      { id: "skills", label: "技能包", keywords: "skill 技能 流程 模板" },
      { id: "lessons", label: "录制", keywords: "recording 录制 回放 操作 重复 自动化 skydive" },
      { id: "mcp", label: "MCP", keywords: "mcp tool 工具 服务 安装 日志 试跑 调试" },
      { id: "memory", label: "记忆本", keywords: "memory 记忆 偏好" },
      { id: "knowledge", label: "知识库", keywords: "knowledge 检索 索引 文档 来源" },
      { id: "node", label: "常开节点", keywords: "node linux 24/7 远程" },
      { id: "usage", label: "用量", keywords: "token usage cost 花费 费用 统计" },
    ],
  },
] as const;

export type Section = (typeof SECTIONS)[number];
export type PageId = Section["pages"][number]["id"] | "settings";

export const sectionOf = (page: PageId): Section | undefined =>
  SECTIONS.find((s) => s.pages.some((p) => p.id === page));
