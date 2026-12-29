import { AgentIcon, ChatIcon, ChevronRightIcon, FolderIcon, HomeIcon, MicIcon, PlugIcon, PlusIcon, SettingsIcon } from "../../shared/icons";
import { SETTINGS_SECTIONS, type SettingsSection } from "../settings/sections";
import { TOURS, type TourId } from "../Tour";
import type { Command } from "../../shared/CommandList";
import { SECTIONS, type PageId } from "./routes";

const ICON = "w-4 h-4";

/** What Ctrl+K offers: the actions, every page and every part of the settings. */
export function baseCommands(act: {
  go: (page: PageId) => void;
  newChat: () => void;
  newTeam: () => void;
  newProject: () => void;
  useMode: (mode: "fast" | "deep") => void;
  toggleDuplex: () => void;
  duplexActive: boolean;
  openPacks: () => void;
  openSettings: (section?: SettingsSection) => void;
  openGuide: (tour: TourId) => void;
}): Command[] {
  const action = (id: string, label: string, keywords: string, icon: Command["icon"], run: () => void, more?: Partial<Command>): Command => ({
    id,
    group: "操作",
    label,
    keywords,
    icon,
    run,
    ...more,
  });
  return [
    action("new-chat", "新对话", "new chat", <PlusIcon className={ICON} />, act.newChat, { quick: true, hint: "Ctrl+N" }),
    action("new-team", "新建 Team", "agent team 团队 群聊 一起做", <AgentIcon className={ICON} />, act.newTeam, { quick: true }),
    action("new-project", "新建项目", "project", <FolderIcon className={ICON} />, act.newProject, { quick: true }),
    action(
      "duplex",
      act.duplexActive ? "结束实时语音对话" : "开启实时语音对话",
      "voice duplex 语音 对讲 打断",
      <MicIcon className={ICON} />,
      act.toggleDuplex,
      { quick: true }
    ),
    action("mode-fast", "切换为快速模式", "fast 快速 对话", <ChatIcon className={ICON} />, () => act.useMode("fast")),
    action("mode-deep", "切换为深度模式（Agents）", "deep agent 深度", <AgentIcon className={ICON} />, () => act.useMode("deep")),
    action("packs", "导入或导出技能包、Bot、项目模板", "import export template pack 模板包", <PlugIcon className={ICON} />, act.openPacks),
    ...TOURS.map((t) => action(`guide:${t.id}`, `走一遍${t.label}`, "onboarding guide tour 使用引导 新手 漫游", <HomeIcon className={ICON} />, () => act.openGuide(t.id))),
    ...SECTIONS.flatMap((s) =>
      s.pages.map((p) => ({
        id: `go:${p.id}`,
        group: "前往",
        label: s.pages.length > 1 ? `${s.label} · ${p.label}` : p.label,
        keywords: `${p.id} ${p.keywords}`,
        icon: <ChevronRightIcon className={ICON} />,
        run: () => act.go(p.id),
      }))
    ),
    ...SETTINGS_SECTIONS.map((s) => ({
      id: `settings:${s.id}`,
      group: "前往",
      label: `设置 · ${s.label}`,
      keywords: `settings ${s.keywords}`,
      icon: <SettingsIcon className={ICON} />,
      run: () => act.openSettings(s.id),
    })),
  ];
}
