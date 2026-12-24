import { useEffect, useState, type ReactNode } from "react";
import { ChevronLeftIcon, CloseIcon, ExpandIcon, MenuIcon, PinIcon, PlusIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import { MenuButton } from "../../shared/menu";
import type { FocusTimerState } from "../../shared/types";
import { IconButton } from "../../shared/ui";
import { MODE_HINT, MODE_LABEL, MODES, holdingBack } from "../status";
import { usePanelStore } from "../store";
import { useFrame, useLayer } from "./frame";

/** The title bar, which moves the window wherever it holds no button. `children` and `actions` are the page's part of
 *  it. The pin waits for the pointer between the two, where the bar is empty anyway: no gap between buttons without it,
 *  and none that moves when it comes. */
function TitleBar({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  const { snap } = usePanelStore();
  const { close, expand } = useFrame();
  const pinned = snap?.panel_pinned ?? false;
  return (
    <header data-tauri-drag-region="deep" data-point className="panel-head">
      <div className="min-w-0 flex-1 flex items-center gap-0.5">{children}</div>
      <IconButton
        label={pinned ? "取消固定" : "固定，点别处也不收起"}
        active={pinned}
        onClick={() => void api.setPanelPinned(!pinned).catch(() => {})}
        className={pinned ? "" : "on-point"}
      >
        <PinIcon />
      </IconButton>
      {actions}
      <IconButton label="在大窗口里打开" onClick={expand}>
        <ExpandIcon />
      </IconButton>
      <IconButton label="收起，Esc" onClick={close}>
        <CloseIcon />
      </IconButton>
    </header>
  );
}

/** Says why Glimpse does not look or keeps quiet, while that is out of the ordinary, and lets that be changed. */
function EyesNote() {
  const { snap, focusTimer } = usePanelStore();
  const says = snap && holdingBack(snap, focusTimer !== null);
  if (!says) return null;
  return (
    <MenuButton
      label="运行模式"
      align="start"
      className="ui-trigger shrink-0"
      items={MODES.map((m) => ({
        label: MODE_LABEL[m],
        hint: MODE_HINT[m],
        checked: m === snap.mode,
        onPick: () => void api.setMode(m).catch(() => {}),
      }))}
    >
      {says}
    </MenuButton>
  );
}

/** The time left of a stretch of focus; more time, or its end, is a click away. */
function FocusClock({ timer }: { timer: FocusTimerState }) {
  const { extendFocus, stopFocus } = usePanelStore();
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, []);
  const secs = Math.max(0, Math.ceil((timer.ends_at - now) / 1000));
  return (
    <MenuButton
      label={`${timer.label}，期间不打扰`}
      note={timer.label}
      className="ui-trigger shrink-0 font-mono-num !text-[var(--accent-text)]"
      items={[
        { label: "再加 5 分钟", onPick: () => extendFocus(5) },
        { label: "结束专注", onPick: stopFocus },
      ]}
    >
      {String(Math.floor(secs / 60)).padStart(2, "0")}:{String(secs % 60).padStart(2, "0")}
    </MenuButton>
  );
}

/** The title bar over the conversation: the menu, a new conversation, and what is out of the ordinary. */
export function ChatHead({ onMenu, children }: { onMenu: () => void; children?: ReactNode }) {
  const { messages, startNewChat, updateInfo, focusTimer } = usePanelStore();
  const newer = updateInfo?.newer;
  return (
    <TitleBar actions={focusTimer && <FocusClock timer={focusTimer} />}>
      <IconButton
        label={newer ? `菜单，有新版本 ${updateInfo.latest}` : "菜单"}
        onClick={onMenu}
        className={newer ? "!text-[var(--accent-text)]" : ""}
      >
        <MenuIcon />
      </IconButton>
      {messages.length > 0 && (
        <IconButton label="新对话，Ctrl N" onClick={startNewChat}>
          <PlusIcon />
        </IconButton>
      )}
      <EyesNote />
      {children}
    </TitleBar>
  );
}

function Layer({ onClose }: { onClose: () => void }) {
  useLayer(onClose);
  return null;
}

/** The title bar of any other page: the way back, its name or its parts, and its own buttons. `onBack` is for a page
 *  that lies over another one; without it the way back leads to the conversation. */
export function PageHead({ title, actions, onBack }: { title: ReactNode; actions?: ReactNode; onBack?: () => void }) {
  const { setTab } = usePanelStore();
  return (
    <TitleBar actions={actions}>
      {onBack && <Layer onClose={onBack} />}
      <IconButton label={onBack ? "返回，Esc" : "回到对话，Esc"} onClick={onBack ?? (() => setTab("chat"))}>
        <ChevronLeftIcon />
      </IconButton>
      {typeof title === "string" ? <h1 className="panel-title flex-1">{title}</h1> : <div className="min-w-0 flex-1">{title}</div>}
    </TitleBar>
  );
}
