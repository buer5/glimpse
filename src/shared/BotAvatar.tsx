import type { Bot } from "./types";

/** What a colleague is doing, shown by how its avatar moves. */
export type BotState = "idle" | "thinking" | "working" | "waiting" | "blocked" | "done";

export const BOT_STATE_LABEL: Record<BotState, string> = {
  idle: "空闲",
  thinking: "在想",
  working: "工作中",
  waiting: "等你确认",
  blocked: "卡住了",
  done: "做完了",
};

export const BOT_SHAPES = ["circle", "squircle", "hex", "drop", "pebble"] as const;
export type BotShape = (typeof BOT_SHAPES)[number];
export const BOT_COLORS = ["#2563EB", "#0E9F9A", "#D97706", "#DB2777", "#7C3AED", "#16A34A", "#EA580C", "#475569"];

function hash(text: string): number {
  let h = 0;
  for (const ch of text.toLowerCase()) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return h;
}

/** The colleague's shape and color: the one it picked, else one drawn from its handle. */
export function botLook(bot: Pick<Bot, "handle" | "look">): { shape: BotShape; color: string } {
  const [shape, color] = bot.look.split(":");
  const h = hash(bot.handle);
  return {
    shape: (BOT_SHAPES as readonly string[]).includes(shape) ? (shape as BotShape) : BOT_SHAPES[h % BOT_SHAPES.length],
    color: BOT_COLORS[Number(color)] ?? BOT_COLORS[(h >>> 3) % BOT_COLORS.length],
  };
}

function Body({ shape, color }: { shape: BotShape; color: string }) {
  switch (shape) {
    case "circle":
      return <circle cx="20" cy="21" r="16" fill={color} />;
    case "squircle":
      return <rect x="4.5" y="5.5" width="31" height="31" rx="11" fill={color} />;
    case "hex":
      return <path d="M20 3.5 35 12v17.5L20 38 5 29.5V12Z" fill={color} stroke={color} strokeWidth="3" strokeLinejoin="round" />;
    case "drop":
      return <path d="M20 3.5c7 7.5 16 14 16 22.5a16 12.5 0 0 1-32 0c0-8.5 9-15 16-22.5Z" fill={color} />;
    case "pebble":
      return <ellipse cx="20" cy="22" rx="17.5" ry="14" fill={color} />;
  }
}

function Eyes({ state }: { state: BotState }) {
  if (state === "done") {
    return (
      <g fill="none" stroke="white" strokeWidth="2.3" strokeLinecap="round">
        <path d="M11.6 22.5q2.9-3.6 5.8 0" />
        <path d="M22.6 22.5q2.9-3.6 5.8 0" />
      </g>
    );
  }
  if (state === "blocked") {
    return (
      <g stroke="white" strokeWidth="2.3" strokeLinecap="round">
        <path d="M12 20.5l5 1.6" />
        <path d="M28 20.5l-5 1.6" />
      </g>
    );
  }
  // Looking up while it waits on the user, down at the work while busy.
  const dy = state === "waiting" ? -1.6 : state === "working" ? 1.2 : 0;
  return (
    <g className="bot-part bot-eyes">
      <ellipse cx="14.5" cy="21" rx="3.4" ry="4.3" fill="white" />
      <ellipse cx="25.5" cy="21" rx="3.4" ry="4.3" fill="white" />
      <g className="bot-part bot-pupils" fill="#111827">
        <circle cx="14.9" cy={21.4 + dy} r="1.85" />
        <circle cx="25.9" cy={21.4 + dy} r="1.85" />
      </g>
    </g>
  );
}

/** A colleague's face: a simple shape with eyes; its motion follows `state`. */
export function BotAvatar({
  bot,
  state = "idle",
  size = 32,
  title,
}: {
  bot: Pick<Bot, "handle" | "look">;
  state?: BotState;
  size?: number;
  title?: string;
}) {
  const { shape, color } = botLook(bot);
  return (
    <svg
      viewBox="0 0 40 40"
      width={size}
      height={size}
      role="img"
      aria-label={title ?? `@${bot.handle} · ${BOT_STATE_LABEL[state]}`}
      className={`bot-avatar bot-${state} shrink-0`}
    >
      {title && <title>{title}</title>}
      <g className="bot-part bot-body">
        <Body shape={shape} color={color} />
        <Eyes state={state} />
      </g>
    </svg>
  );
}
