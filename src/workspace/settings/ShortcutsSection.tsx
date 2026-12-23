import { useEffect, useState, type KeyboardEvent } from "react";
import { Group, Note, Panel, Row } from "./fields";
import { useVoice, type Config } from "./stored";

const GLOBAL = [
  { key: "hotkey_summon", label: "打开或收起 Glimpse", standard: "Alt+Space" },
  { key: "hotkey_control", label: "操控桌面", standard: "Alt+Shift+C" },
  { key: "hotkey_stealth", label: "马上隐藏所有窗口", standard: "Ctrl+Shift+H" },
] as const;

const VOICE = [
  { key: "ptt_hotkey", label: "按住说话", standard: "Alt+V" },
  { key: "hotkey_rewrite", label: "说话改写选中的文字", standard: "Alt+D" },
  { key: "hotkey_duplex", label: "实时语音对话", standard: "Alt+C" },
  { key: "hotkey_transcript", label: "会议转写", standard: "Alt+M" },
] as const;

/** Shortcuts that cannot be changed; the others must stay clear of them. */
const FIXED = [
  { keys: "Alt+Shift+Space", label: "打开大窗口" },
  { keys: "Alt+Shift+G", label: "扫一眼屏幕" },
  { keys: "Ctrl+K", label: "搜索和命令" },
  { keys: "Ctrl+N", label: "新对话" },
  { keys: "Ctrl+,", label: "设置" },
  { keys: "↑ ↓", label: "输入框空着时，翻出问过的话" },
  { keys: "Shift+Enter", label: "换行" },
  { keys: "Esc", label: "收起最上面的一层" },
];

const same = (a: string, b: string) => a.replace(/\s+/g, "").toLowerCase() === b.replace(/\s+/g, "").toLowerCase();

const NAMED_KEYS: Record<string, string> = {
  Space: "Space",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backquote: "`",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Tab: "Tab",
  Enter: "Enter",
};

/** `Ctrl+Alt+K` for the keys held down, by their place on the keyboard; null until there is a modifier and a key. */
function comboOf(e: KeyboardEvent): string | null {
  const held = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter(Boolean);
  if (held.length === 0) return null;
  const letter = /^(?:Key|Digit)(\w)$/.exec(e.code)?.[1] ?? (/^F\d{1,2}$/.test(e.code) ? e.code : NAMED_KEYS[e.code]);
  return letter ? [...held, letter].join("+") : null;
}

function Recorder({ label, value, takenBy, onCommit }: { label: string; value: string; takenBy: (combo: string) => string | undefined; onCommit: (next: string) => void }) {
  const [draft, setDraft] = useState(value);
  const [asking, setAsking] = useState(false);
  useEffect(() => setDraft(value), [value]);
  const clash = draft && takenBy(draft);
  const commit = (next: string) => {
    if (!same(next, value) && !(next && takenBy(next))) onCommit(next);
  };
  return (
    <Row title={label} state={clash ? `「${clash}」已经在用这个组合` : asking && "按下新的组合键，退格清除"} tone={clash ? "danger" : "muted"}>
      <input
        aria-label={label}
        spellCheck={false}
        value={draft}
        placeholder="没有设"
        onFocus={() => setAsking(true)}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          const plain = !e.ctrlKey && !e.altKey && !e.metaKey && !e.shiftKey;
          if (plain && (e.key === "Backspace" || e.key === "Delete")) {
            e.preventDefault();
            setDraft("");
            commit("");
          } else if (plain && e.key === "Escape") {
            setDraft(value);
          } else if (plain && e.key === "Enter") {
            commit(draft.trim());
          } else {
            const combo = comboOf(e);
            if (!combo) return;
            e.preventDefault();
            setDraft(combo);
            commit(combo);
          }
        }}
        onBlur={() => {
          setAsking(false);
          if (clash) setDraft(value);
          else commit(draft.trim());
        }}
        className="ui-input font-code !w-[180px]"
      />
    </Row>
  );
}

export function ShortcutsSection({ config: { cfg, update } }: { config: Config }) {
  const { voice, error, update: updateVoice } = useVoice();
  if (!voice) return error ? <Note>{error}</Note> : null;
  const all = [
    ...GLOBAL.map((h) => ({ ...h, value: cfg[h.key] ?? "", save: (next: string) => void update({ [h.key]: next }) })),
    ...VOICE.map((h) => ({ ...h, value: voice.config[h.key] ?? "", save: (next: string) => void updateVoice({ [h.key]: next }) })),
  ];
  const takenBy = (key: string) => (combo: string) =>
    all.find((h) => h.key !== key && same(h.value, combo))?.label ?? FIXED.find((f) => same(f.keys, combo))?.label;
  const standard = all.every((h) => same(h.value, h.standard));
  const reset = () => {
    void update(Object.fromEntries(GLOBAL.map((h) => [h.key, h.standard])));
    void updateVoice(Object.fromEntries(VOICE.map((h) => [h.key, h.standard])));
  };
  return (
    <>
      {error && <Note>{error}</Note>}
      <Panel>
        {all.map((h) => (
          <Recorder key={h.key} label={h.label} value={h.value} takenBy={takenBy(h.key)} onCommit={h.save} />
        ))}
        {!standard && (
          <button type="button" onClick={reset} className="ui-link block px-row py-2.5 text-ui">
            恢复默认
          </button>
        )}
      </Panel>
      <Panel>
        <Group title="改不了的" value={FIXED.slice(0, 3).map((f) => `${f.label} ${f.keys}`).join(" · ")}>
          {FIXED.map((f) => (
            <Row key={f.keys} title={f.label}>
              <span className="font-code text-ui text-[var(--text-secondary)]">{f.keys}</span>
            </Row>
          ))}
        </Group>
      </Panel>
    </>
  );
}
