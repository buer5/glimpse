import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { AssistantAvatar } from "../shared/AgentCloud";
import type { SettingsSection } from "./settings/sections";
import { useConfig, useVoice } from "./settings/stored";
import type { PageId } from "./shell/routes";

/** The tours there are: one for whoever is new here, and one for what each major version brought, latest first. */
export const TOURS = [
  { id: "new", label: "新用户引导" },
  { id: "4.0", label: "4.0 新功能" },
] as const;
export type TourId = (typeof TOURS)[number]["id"];

/** The latest major version whose tour, or the one for new users, was walked or passed over. */
const EDITION = TOURS[1].id;
const SEEN_KEY = "glimpse.tour.seen";
/** Left by the introduction of 3.x. */
const BEFORE_KEY = "glimpse.onboarding.done";

/** The tour to begin with: someone who comes from an earlier version is only shown what is new. */
export const tourDue = (): TourId | null => {
  try {
    const seen = window.localStorage.getItem(SEEN_KEY);
    if (seen === EDITION) return null;
    return seen || window.localStorage.getItem(BEFORE_KEY) ? EDITION : "new";
  } catch {
    return null;
  }
};

interface Stop {
  title: string;
  text: ReactNode;
  /** Goes to where it is. */
  go?: () => void;
  /** What it points at; without it, or while that is not there, the words stand in the middle. */
  at?: string;
  /** Ends the tour right here, to do it now. */
  now?: string;
}

interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
  radius: number;
}

const GAP = 14;
const EDGE = 16;
const AROUND = 6;

/** Where `selector` is right now, with a little room around it, kept inside the window. */
function boxOf(selector: string): Box | null {
  // The first one that shows: the settings keep a part they are not on.
  const el = [...document.querySelectorAll(selector)].find((e) => e.getClientRects().length > 0);
  if (!el) return null;
  const r = el.getBoundingClientRect();
  const style = getComputedStyle(el);
  const left = Math.max(4, r.left - AROUND);
  const top = Math.max(4, r.top - AROUND);
  return {
    left,
    top,
    width: Math.min(window.innerWidth - 4, r.right + AROUND) - left,
    height: Math.min(window.innerHeight - 4, r.bottom + AROUND) - top,
    // Radii are lengthened by --smooth, see app.css.
    radius: (parseFloat(style.borderTopLeftRadius) || 8) + AROUND * (Number(style.getPropertyValue("--smooth")) || 1),
  };
}

const same = (a: Box | null, b: Box | null) => a === b || (a !== null && b !== null && (Object.keys(a) as (keyof Box)[]).every((k) => Math.abs(a[k] - b[k]) < 0.5));

/** Follows what the stop points at: pages come in with a motion and their content comes later. */
function useBox(selector: string | undefined): Box | null {
  const [box, setBox] = useState<Box | null>(null);
  useEffect(() => {
    if (!selector) {
      setBox(null);
      return;
    }
    let frame = 0;
    const look = () => {
      const next = boxOf(selector);
      setBox((cur) => (same(cur, next) ? cur : next));
      frame = requestAnimationFrame(look);
    };
    look();
    return () => cancelAnimationFrame(frame);
  }, [selector]);
  return box;
}

/** Beside `box` where there is room, below it at best; in the middle without one. */
function placeOf(box: Box | null, w: number, h: number): { left: number; top: number } {
  const [W, H] = [window.innerWidth, window.innerHeight];
  const inside = (x: number, size: number, all: number) => Math.min(Math.max(EDGE, x), Math.max(EDGE, all - size - EDGE));
  if (!box) return { left: (W - w) / 2, top: (H - h) / 2 };
  const [right, bottom] = [box.left + box.width, box.top + box.height];
  const across = inside(box.left + Math.min(0, (box.width - w) / 2), w, W);
  const along = inside(box.top, h, H);
  if (bottom + GAP + h + EDGE <= H) return { left: across, top: bottom + GAP };
  if (box.top - GAP - h >= EDGE) return { left: across, top: box.top - GAP - h };
  if (right + GAP + w + EDGE <= W) return { left: right + GAP, top: along };
  if (box.left - GAP - w >= EDGE) return { left: box.left - GAP - w, top: along };
  // It fills the window: the words lie on it.
  return { left: right - w - EDGE, top: bottom - h - EDGE };
}

/** A walk past the places worth knowing, on the real pages. Arrow keys go on and back, Escape ends it. */
export function Tour({ tour, page, onGo, onSettings, onClose }: { tour: TourId; page: PageId; onGo: (page: PageId) => void; onSettings: (section: SettingsSection) => void; onClose: () => void }) {
  const { cfg } = useConfig();
  const { voice } = useVoice();
  const from = useRef(page);
  const [at, setAt] = useState(0);
  const card = useRef<HTMLDivElement>(null);
  const next = useRef<HTMLButtonElement>(null);
  const title = useId();
  const [connect] = useState(() => ({ needed: null as boolean | null }));
  // Asked once: a key saved meanwhile must not take a stop away.
  if (cfg && connect.needed === null) connect.needed = !cfg.has_api_key;

  const keys = cfg
    ? [
        { does: "打开或收起小窗", keys: cfg.hotkey_summon },
        { does: "让它操作电脑", keys: cfg.hotkey_control },
        { does: "按住说话", keys: voice?.config.ptt_hotkey },
      ].filter((k) => k.keys)
    : [];
  const everywhere: (Stop | false | null)[] = [
    { title: "欢迎来到 Glimpse", text: "用一分钟看看各处在哪。随时可以跳过，以后在「设置 → 通用」里能重走。" },
    connect.needed && {
      title: "先接上模型",
      text: "填一个 API Key，或者用本机的 Ollama。",
      go: () => onSettings("model"),
      at: '[role="region"] .ui-panel',
      now: "现在就填",
    },
    { title: "从这里开始", text: "问一句，或者交代一件事。写上字之后，可以选直接对话还是交给 Agents 去做。", go: () => onGo("home"), at: ".ui-entry" },
    { title: "对话", text: "「+」里可以带上图片、屏幕画面，或者用 @ 点名一个 Bot；右边选怎么回答。", go: () => onGo("chat"), at: ".composer" },
    { title: "规划", text: "日程、待办、提醒、例行任务和做好的成品。在对话里说一句，也会记到这里。", go: () => onGo("calendar"), at: ".page-tabs [role=tablist]" },
    { title: "Bots", text: "每个 Bot 有自己的对话和分工。派了活它就自己去做，你随时可以看着、插话或接手。", go: () => onGo("bots"), at: '[data-tour="bots"]' },
    { title: "Team", text: "拉几个 Bot 群聊，大家同时想、同时说，也能跟其中几个私聊；或者给一个目标，让他们分工做完再交给你。", go: () => onGo("bots"), at: '[data-tour="team"]' },
    { title: "生态", text: "给它装技能包、接上 MCP 工具，管它记住的事和知识库，也能看用量花在了哪里。", go: () => onGo("skills"), at: ".page-tabs [role=tablist]" },
    { title: "做完了叫你", text: "对话、Agent、Bots、Team 各自选怎么通知、什么时候通知。点一下通知就到对应的地方。", go: () => onSettings("notify"), at: '[role="region"] .ui-panel', now: "现在就设" },
    { title: "看屏幕由你定", text: "你停下来时它会看一眼屏幕，好在需要时帮上忙。哪些程序不看由你定，也可以整个关掉。", go: () => onSettings("privacy"), at: '[role="region"] .ui-panel', now: "现在就设" },
    { title: "找不到就搜", text: "Ctrl K 能搜对话、页面、设置和命令，也能直接问。", go: () => onGo("home"), at: '[data-tour="search"]' },
    {
      title: "不开窗口也在",
      text: (
        <>
          点一下角落的小球打开小窗，双击打开这个大窗口；在别的程序里选中文字，可以翻译和解释。
          <span className="mt-3 grid gap-1.5">
            {keys.map((k) => (
              <span key={k.does} className="flex justify-between gap-4">
                {k.does}
                <span className="font-code text-ui text-[var(--text-primary)]">{k.keys}</span>
              </span>
            ))}
          </span>
        </>
      ),
      go: () => onGo("home"),
    },
  ];
  const latest: Stop[] = [
    { title: "Glimpse 4.0 新功能", text: "挑几处变化大的看看。随时可以跳过，以后在「设置 → 通用」里能重走。" },
    {
      title: "Skydive 替你操作电脑",
      text: cfg?.hotkey_control ? `按 ${cfg.hotkey_control} 叫出来，说或写要做什么，它看着屏幕动手。连按两次 Esc 随时停下。` : "说或写要做什么，它看着屏幕动手。连按两次 Esc 随时停下。",
      go: () => onSettings("agents"),
      at: '[role="region"] .ui-panel',
    },
    { title: "录一遍，以后照着做", text: "在 Skydive 里录下一串操作，起个名字，下次说名字就重做一遍。", go: () => onGo("lessons"), at: ".page-tabs [role=tablist]" },
    { title: "Bots 能一起聊", text: "拉个群，大家同时想、同时说。点右上角的「私聊」，能单独跟一个或几个 Bot 说，别的 Bot 看不到。", go: () => onGo("bots"), at: '[data-tour="team"]' },
    {
      title: "Bots 会自己开口",
      text: "它们有事会来找你，也会互相商量；群里只留一行小字，点开就能看。多久看一次、一天几次由你定。",
      go: () => onGo("bots"),
      at: '[data-tour="bots"]',
    },
    { title: "主模型断了接着用", text: "存好一份备用配置，主接口限流或连不上时自动顶上。", go: () => onSettings("model"), at: '[role="region"] .ui-panel', now: "现在就设" },
    { title: "做完了叫你", text: "对话、Agent、Bots、Team 各自选怎么通知、什么时候通知。", go: () => onSettings("notify"), at: '[role="region"] .ui-panel', now: "现在就设" },
  ];
  const stops = (tour === "new" ? everywhere : latest).filter((s): s is Stop => Boolean(s));
  const stop = stops[Math.min(at, stops.length - 1)];
  const last = at >= stops.length - 1;
  const box = useBox(stop.at);
  const [size, setSize] = useState({ w: 0, h: 0 });
  useLayoutEffect(() => {
    const { offsetWidth: w, offsetHeight: h } = card.current ?? { offsetWidth: 0, offsetHeight: 0 };
    if (w !== size.w || h !== size.h) setSize({ w, h });
  });

  const ready = cfg !== null;
  const end = (stay: boolean) => {
    window.localStorage.setItem(SEEN_KEY, EDITION);
    if (!stay) onGo(from.current);
    onClose();
  };
  const step = (by: 1 | -1) => {
    if (by === 1 && last) return end(false);
    const to = Math.max(0, at + by);
    stops[to].go?.();
    setAt(to);
  };
  const act = useRef({ step, end });
  act.current = { step, end };
  useEffect(() => {
    if (!ready) return;
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") act.current.end(false);
      else if (e.key === "ArrowRight") act.current.step(1);
      else if (e.key === "ArrowLeft") act.current.step(-1);
      else if (e.key === "Tab") {
        const buttons = [...(card.current?.querySelectorAll("button") ?? [])];
        const now = buttons.indexOf(document.activeElement as HTMLButtonElement);
        buttons[(now + (e.shiftKey ? -1 : 1) + buttons.length) % buttons.length]?.focus();
      } else if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      e.stopPropagation();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [ready]);
  useEffect(() => next.current?.focus({ preventScroll: true }), [at, ready]);
  if (!ready) return null;

  const place = placeOf(box, size.w, size.h);
  return (
    <div className="tour" data-aims={box !== null}>
      <div className="tour-light" style={box ? { left: box.left, top: box.top, width: box.width, height: box.height, borderRadius: box.radius } : undefined} />
      <div ref={card} role="dialog" aria-modal="true" aria-labelledby={title} className="tour-card" style={{ left: place.left, top: place.top, opacity: size.w ? 1 : 0 }}>
        <div key={at} className="tour-words">
          {at === 0 && <AssistantAvatar size={40} agent={null} />}
          <h2 id={title}>{stop.title}</h2>
          <div className="tour-text">{stop.text}</div>
          {stop.now && (
            <button type="button" onClick={() => end(true)} className="ui-btn ui-btn-sm mt-1">
              {stop.now}
            </button>
          )}
        </div>
        <div className="flex items-center gap-1.5">
          <span className="mr-auto font-mono-num text-ui text-[var(--text-muted)]">
            {at + 1} / {stops.length}
          </span>
          {!last && (
            <button type="button" onClick={() => end(false)} className="ui-link px-1.5 text-ui">
              跳过
            </button>
          )}
          {at > 0 && (
            <button type="button" onClick={() => step(-1)} className="ui-btn">
              上一步
            </button>
          )}
          <button ref={next} type="button" onClick={() => step(1)} className="ui-btn-primary">
            {last ? "开始用" : at === 0 ? "走一遍" : "下一步"}
          </button>
        </div>
      </div>
    </div>
  );
}
