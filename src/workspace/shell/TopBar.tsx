import { AssistantAvatar } from "../../shared/AgentCloud";
import { ChevronDownIcon, PlusIcon, SearchIcon, SettingsIcon } from "../../shared/icons";
import { IconButton } from "../../shared/ui";
import { MenuButton, type MenuItems } from "../../shared/menu";
import { SECTIONS, sectionOf, type PageId } from "./routes";

/** Where you are, a search, the settings and a new conversation. The rest that belongs to Glimpse as a whole is behind its name. */
export function TopBar({
  page,
  menu,
  onGo,
  onSearch,
  onSettings,
  onNewChat,
}: {
  page: PageId;
  menu: MenuItems;
  onGo: (page: PageId) => void;
  onSearch: () => void;
  onSettings: () => void;
  onNewChat: () => void;
}) {
  const current = sectionOf(page);
  return (
    <header className="shell-bar">
      <MenuButton label="Glimpse 的设置、外观和引导" align="start" items={menu} className="shell-brand">
        <AssistantAvatar size={26} agent={null} />
        <span>Glimpse</span>
        <ChevronDownIcon className="w-3.5 h-3.5" />
      </MenuButton>
      <nav aria-label="主导航" className="shell-nav">
        {SECTIONS.map((s) => (
          <button
            key={s.label}
            type="button"
            data-label={s.label}
            aria-current={s === current ? "page" : undefined}
            onClick={() => s !== current && onGo(s.pages[0].id)}
          >
            {s.label}
          </button>
        ))}
      </nav>
      <div className="flex items-center gap-1.5">
        <span data-tour="search" className="flex rounded-[var(--r-control)]">
          <IconButton label="搜索，Ctrl K" onClick={onSearch}>
            <SearchIcon />
          </IconButton>
        </span>
        <IconButton label="设置，Ctrl ," active={page === "settings"} onClick={onSettings}>
          <SettingsIcon />
        </IconButton>
        <button type="button" title="Ctrl N" onClick={onNewChat} className="ui-btn-primary">
          <PlusIcon className="w-4 h-4" />
          新对话
        </button>
      </div>
    </header>
  );
}
