import {
  AgentIcon,
  BookIcon,
  BrainIcon,
  ChatIcon,
  ClockIcon,
  EditIcon,
  FileIcon,
  FolderIcon,
  GlobeIcon,
  ListIcon,
  NoteIcon,
  PlugIcon,
  RepeatIcon,
  ScanIcon,
  SearchIcon,
  TerminalIcon,
  TodayIcon,
} from "../icons";
import type { TodoItem, ToolCard } from "../types";

/** The agent's step list on a `Checklist` card (called `Todo` in older runs). */
export function todoItems(card: ToolCard): TodoItem[] | null {
  return (card.tool === "Checklist" || card.tool === "Todo") && card.detail
    ? (JSON.parse(card.detail) as TodoItem[])
    : null;
}

const VERB: Record<string, string> = {
  Read: "读取",
  List: "查看目录",
  Glob: "查找文件",
  Search: "搜索",
  WebSearch: "检索网页",
  WebFetch: "抓取网页",
  Browser: "操作网页",
  ScreenScans: "看扫屏摘要",
  Info: "查资料",
  Life: "记录生活",
  Task: "子代理调研",
  Checklist: "更新任务清单",
  Agenda: "查日程",
  Calendar: "处理日程",
  Todo: "处理待办",
  Remind: "处理提醒",
  Routine: "处理例行任务",
  Memory: "翻记忆本",
  Project: "处理项目",
  Knowledge: "查知识库",
  Team: "联系团队",
  Agent: "申请 Agents 模式",
  Ask: "问你",
  Write: "写入",
  Edit: "修改",
  Command: "运行",
  ComputerUse: "桌面操控",
};

/** Tools of the MCP servers the user connected are called `mcp__{server}__{tool}`. */
export const isConnectedTool = (tool: string) => tool.startsWith("mcp__");

export const toolVerb = (tool: string) => (isConnectedTool(tool) ? "外部工具" : (VERB[tool] ?? tool));

export const toolDoing = (tool: string) => `正在${isConnectedTool(tool) ? "调用" : ""}${toolVerb(tool)}`;

/** What a call that holds still needs from you. */
export const waitingFor = (card: ToolCard) => (card.tool === "Ask" ? "等你回答" : "等你同意");

export function toolIcon(tool: string, cls = "w-3.5 h-3.5 shrink-0") {
  if (tool === "Command") return <TerminalIcon className={cls} />;
  if (tool === "ComputerUse") return <AgentIcon className={cls} />;
  if (tool === "List") return <FolderIcon className={cls} />;
  if (tool === "Search" || tool === "Glob") return <SearchIcon className={cls} />;
  if (tool === "WebSearch" || tool === "WebFetch" || tool === "Browser" || tool === "Info") return <GlobeIcon className={cls} />;
  if (tool === "ScreenScans") return <ScanIcon className={cls} />;
  if (tool === "Life") return <NoteIcon className={cls} />;
  if (tool === "Task" || tool === "Agent" || tool === "Team") return <AgentIcon className={cls} />;
  if (tool === "Ask") return <ChatIcon className={cls} />;
  if (tool === "Project") return <FolderIcon className={cls} />;
  if (tool === "Todo" || tool === "Checklist") return <ListIcon className={cls} />;
  if (tool === "Agenda" || tool === "Calendar") return <TodayIcon className={cls} />;
  if (tool === "Remind") return <ClockIcon className={cls} />;
  if (tool === "Routine") return <RepeatIcon className={cls} />;
  if (tool === "Memory") return <BrainIcon className={cls} />;
  if (tool === "Knowledge") return <BookIcon className={cls} />;
  if (tool === "Write" || tool === "Edit") return <EditIcon className={cls} />;
  if (isConnectedTool(tool)) return <PlugIcon className={cls} />;
  return <FileIcon className={cls} />;
}

/** "读取了 3 个文件，运行了 2 个命令" for a run of consecutive tool calls. */
export function activitySummary(cards: ToolCard[]): string {
  const n = (pred: (c: ToolCard) => boolean) => cards.filter(pred).length;
  const parts: string[] = [];
  const reads = n((c) => c.tool === "Read");
  const looks = n((c) => c.tool === "List" || c.tool === "Glob" || c.tool === "Search");
  const searches = n((c) => c.tool === "WebSearch");
  const fetches = n((c) => c.tool === "WebFetch");
  const pages = n((c) => c.tool === "Browser" && c.status === "done");
  const writes = n((c) => (c.tool === "Write" || c.tool === "Edit") && c.status === "done");
  const commands = n((c) => c.tool === "Command" && c.status === "done");
  const lives = n((c) => c.tool === "Life" && c.status === "done");
  const tasks = n((c) => c.tool === "Task");
  const agendas = n((c) => c.tool === "Agenda");
  const infos = n((c) => c.tool === "Info");
  const events = n((c) => c.tool === "Calendar" && c.status === "done");
  const todos = n((c) => c.tool === "Todo" && !c.detail && c.status === "done");
  const reminds = n((c) => c.tool === "Remind" && c.status === "done");
  const routines = n((c) => c.tool === "Routine" && c.status === "done");
  const memories = n((c) => c.tool === "Memory" && c.status === "done");
  const lookups = n((c) => c.tool === "Knowledge");
  const connected = n((c) => isConnectedTool(c.tool) && c.status === "done");
  const controlRuns = n((c) => c.tool === "ComputerUse");
  const asks = n((c) => c.tool === "Ask" && c.status === "done");
  if (reads) parts.push(`读取了 ${reads} 个文件`);
  if (looks) parts.push(`查找了 ${looks} 次`);
  if (searches) parts.push(`检索了 ${searches} 次网页`);
  if (fetches) parts.push(`抓取了 ${fetches} 个网页`);
  if (pages) parts.push(`操作了 ${pages} 次网页`);
  if (tasks) parts.push(`派发了 ${tasks} 个子代理`);
  if (controlRuns) parts.push(`执行了 ${controlRuns} 次桌面操控`);
  if (writes) parts.push(`写入了 ${writes} 个文件`);
  if (commands) parts.push(`运行了 ${commands} 个命令`);
  if (lives) parts.push(`记录了 ${lives} 条生活安排`);
  if (agendas) parts.push("查了日程");
  if (events) parts.push(`处理了 ${events} 次日程`);
  if (infos) parts.push(`查了 ${infos} 次资料`);
  if (todos) parts.push(`处理了 ${todos} 条待办`);
  if (reminds) parts.push(`处理了 ${reminds} 个提醒`);
  if (routines) parts.push(`处理了 ${routines} 次例行任务`);
  if (memories) parts.push(`翻了 ${memories} 次记忆本`);
  if (lookups) parts.push(`查了 ${lookups} 次知识库`);
  if (connected) parts.push(`调用了 ${connected} 次外部工具`);
  if (asks) parts.push(`问了你 ${asks} 个问题`);
  if (n((c) => todoItems(c) !== null) && parts.length === 0) parts.push("更新了任务清单");
  return parts.join("，");
}

const APPROVAL: Record<string, string> = {
  Command: "运行命令",
  Write: "写入文件",
  Edit: "修改文件",
  Browser: "操作网页",
  ComputerUse: "操控桌面",
  Calendar: "改动你的日程",
  Todo: "改动你的待办",
  Remind: "改动你的提醒",
  Routine: "改动例行任务",
  Project: "新建项目",
  Knowledge: "改动知识库",
  Memory: "改动你的记忆本",
  Life: "改动习惯或日子",
};

/** What a call that waits for a yes wants to do; `who` is asking. */
export const approvalTitle = (tool: string, who: string) =>
  `${who} 想${isConnectedTool(tool) ? "调用外部工具" : (APPROVAL[tool] ?? `执行 ${tool}`)}`;
