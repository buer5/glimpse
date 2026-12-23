import { useRef, useState, type ReactNode } from "react";
import { AGENT_MODES, THINKING } from "./modes";
import { AGENT_SCOPE_SPEC } from "../agentScope";
import { CheckIcon, ChevronDownIcon } from "../icons";
import type { AgentMode, InteractionMode, ModelTier, ThinkingLevel } from "../types";
import { Segmented } from "../ui";
import { Popup } from "../menu";

/** A label in the composer that says how things are set, and the panel that changes them. */
function SetMenu({
  label,
  title,
  disabled,
  trigger,
  onClose,
  children,
}: {
  label: string;
  title: string;
  disabled: boolean;
  trigger: ReactNode;
  onClose?: () => void;
  children: (close: () => void) => ReactNode;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const close = () => {
    setOpen(false);
    onClose?.();
  };
  return (
    <>
      <button
        ref={button}
        type="button"
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        title={title}
        onClick={() => (open ? close() : setOpen(true))}
        className="ui-trigger min-w-0"
      >
        <span className="min-w-0 truncate">{trigger}</span>
        <ChevronDownIcon className="w-3 h-3 shrink-0" />
      </button>
      {open && (
        <Popup from={button.current!} label={label} role="menu" className="w-[284px]" onClose={close}>
          {children(close)}
        </Popup>
      )}
    </>
  );
}

function Choice({ active, label, desc, icon, onPick }: { active: boolean; label: string; desc: string; icon?: ReactNode; onPick: () => void }) {
  return (
    <button type="button" role="menuitemradio" aria-checked={active} onClick={onPick} className="ui-menu-item">
      {icon}
      <span className="min-w-0 flex-1">
        <span className="block font-medium">{label}</span>
        <span className="block text-caption leading-snug text-[var(--text-muted)]">{desc}</span>
      </span>
      {active && <CheckIcon className="w-4 h-4 shrink-0 text-[var(--accent-text)]" />}
    </button>
  );
}

const WAYS: { id: InteractionMode; label: string; desc: string }[] = [
  { id: "fast", label: "对话", desc: "马上回答，能看图和屏幕" },
  { id: "deep", label: "Agents", desc: "动手做：改文件、跑命令、开网页" },
  { id: "voice", label: "语音", desc: "你说一句，它答一句" },
];

const TIERS = [
  { id: "Light", label: "快速" },
  { id: "Deep", label: "深度" },
] as const;

const DEPTHS = THINKING.map((t) => ({ id: t.v ?? ("" as const), label: t.label }));

/** How the next message is answered: by whom, with which model, and after how much thought. */
export function AnswerMenu({
  mode,
  tier,
  level,
  disabled,
  onMode,
  onTier,
  onLevel,
}: {
  mode: InteractionMode;
  tier: ModelTier;
  level: ThinkingLevel | null;
  disabled: boolean;
  onMode: (m: InteractionMode) => void;
  onTier: (t: ModelTier) => void;
  onLevel: (l: ThinkingLevel | null) => void;
}) {
  const depth = level && THINKING.find((t) => t.v === level)?.label;
  // Only what differs from the usual is spelled out.
  const says = [WAYS.find((w) => w.id === mode)?.label, tier === "Deep" && "深度模型", depth && `${depth}度思考`].filter(Boolean).join(" · ");
  return (
    <SetMenu label="怎么回答" title="怎么回答" disabled={disabled} trigger={says}>
      {(close) => (
        <>
          {WAYS.map((w) => (
            <Choice
              key={w.id}
              active={mode === w.id}
              label={w.label}
              desc={w.desc}
              onPick={() => {
                close();
                onMode(w.id);
              }}
            />
          ))}
          <div className="menu-part">
            <div className="menu-set">
              模型
              <Segmented label="模型" value={tier} options={TIERS} onChange={onTier} />
            </div>
            <div className="menu-set">
              思考
              <Segmented label="思考" value={level ?? ""} options={DEPTHS} onChange={(l) => onLevel(l || null)} />
            </div>
          </div>
        </>
      )}
    </SetMenu>
  );
}

/** What the agent may do without asking. Turbo asks first. */
export function AgentModeMenu({ mode, disabled, onChange }: { mode: AgentMode; disabled: boolean; onChange: (m: AgentMode) => void }) {
  const [asked, setAsked] = useState(false);
  const current = AGENT_MODES.find((x) => x.v === mode) ?? AGENT_MODES[2];
  const look = (m: AgentMode) => (m === "Turbo" ? "text-[var(--warning)]" : "text-[var(--text-secondary)]");
  return (
    <SetMenu
      label="哪些事要先问我"
      title={current.desc}
      disabled={disabled}
      onClose={() => setAsked(false)}
      trigger={
        <span className={`flex items-center gap-1.5 ${mode === "Turbo" ? "text-[var(--warning)]" : ""}`}>
          <current.Icon className="w-4 h-4" />
          {current.label}
        </span>
      }
    >
      {(close) =>
        asked ? (
          <div className="p-2.5">
            <h3 className="font-semibold">开启 Turbo？</h3>
            <p className="mt-1.5 text-ui leading-relaxed text-[var(--text-secondary)]">
              Agent 会直接执行所有操作，包括改写、删除文件和运行任意命令，工作区内外都一样。适合你完全信任的任务。
            </p>
            <div className="mt-3 flex justify-end gap-1.5">
              <button type="button" onClick={() => setAsked(false)} className="ui-btn">
                取消
              </button>
              <button
                type="button"
                onClick={() => {
                  onChange("Turbo");
                  close();
                }}
                className="ui-btn-primary"
              >
                开启 Turbo
              </button>
            </div>
          </div>
        ) : (
          AGENT_MODES.map((o) => (
            <Choice
              key={o.v}
              active={mode === o.v}
              label={o.label}
              desc={`${AGENT_SCOPE_SPEC[o.v].shortAuto} · ${AGENT_SCOPE_SPEC[o.v].shortGate}`}
              icon={<o.Icon className={`w-4 h-4 shrink-0 ${look(o.v)}`} />}
              onPick={() => {
                if (o.v === "Turbo" && mode !== "Turbo") {
                  setAsked(true);
                  return;
                }
                onChange(o.v);
                close();
              }}
            />
          ))
        )
      }
    </SetMenu>
  );
}
