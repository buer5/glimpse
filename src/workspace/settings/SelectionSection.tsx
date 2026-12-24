import { useState, type FormEvent } from "react";
import { CloseIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { SelectionMenuConfig, SelectionTranslatePriority, TranslateEngineCheck } from "../../shared/types";
import { Choice } from "../../shared/menu";
import { Group, Note, Panel, Row, Toggle } from "./fields";
import { useSelectionMenu } from "./stored";

/** When the menu shows: at every selection, or only with a key held down. */
const TRIGGERS = [
  { id: "direct", label: "选中就弹" },
  { id: "alt", label: "按住 Alt" },
  { id: "ctrl", label: "按住 Ctrl" },
  { id: "shift", label: "按住 Shift" },
] as const;

const LANGUAGES: readonly { id: string; label: string; hint?: string }[] = [
  { id: "auto", label: "中英互译" },
  { id: "zh-CN", label: "简体中文" },
  { id: "en", label: "English" },
  { id: "ja", label: "日本語" },
  { id: "ko", label: "한국어" },
];

const ENGINES: readonly { id: SelectionTranslatePriority; label: string }[] = [
  { id: "stable", label: "稳定优先" },
  { id: "google_first", label: "先用 Google" },
  { id: "microsoft_first", label: "先用 Microsoft" },
];

const labelOf = (list: readonly { id: string; label: string }[], id: string) => list.find((x) => x.id === id)?.label ?? id;

export function SelectionSection() {
  const { value: cfg, error, update } = useSelectionMenu();
  const [program, setProgram] = useState("");
  const [check, setCheck] = useState<TranslateEngineCheck | "busy" | null>(null);
  if (!cfg) return error ? <Note>{error}</Note> : null;
  const save = (patch: Partial<SelectionMenuConfig>) => void update((now) => ({ ...now, ...patch }));

  const add = (e: FormEvent) => {
    e.preventDefault();
    const name = program.trim();
    setProgram("");
    if (!cfg.process_blacklist.some((p) => p.toLowerCase() === name.toLowerCase())) save({ process_blacklist: [...cfg.process_blacklist, name] });
  };
  const test = () => {
    setCheck("busy");
    api
      .testSelectionTranslateEngines()
      .then(setCheck)
      .catch(() => setCheck(null));
  };

  return (
    <>
      {error && <Note>{error}</Note>}
      <Panel>
        <Toggle label="选中文字时显示翻译和解释" desc="在任何程序里拖选或双击选词" checked={cfg.enabled} onChange={(enabled) => save({ enabled })} />
        {cfg.enabled && (
          <>
            <Row title="怎么触发">
              <Choice
                label="怎么触发"
                value={cfg.trigger_mode === "direct" ? "direct" : cfg.modifier}
                options={TRIGGERS}
                onChange={(t) => save(t === "direct" ? { trigger_mode: "direct" } : { trigger_mode: "modifier", modifier: t })}
              />
            </Row>
            <Toggle
              label="全屏时不出现"
              desc="玩游戏、看视频或共享屏幕时"
              checked={cfg.fullscreen_silent}
              onChange={(fullscreen_silent) => save({ fullscreen_silent })}
            />
          </>
        )}
      </Panel>

      <Panel>
        {cfg.enabled && (
          <Group title="这些程序里不出现" value={cfg.process_blacklist.join("、") || "都出现"}>
            <div className="ui-block flex flex-wrap items-center gap-1.5">
              {cfg.process_blacklist.map((p) => (
                <span key={p} className="ui-pick !cursor-default !pr-1.5 font-code">
                  {p}
                  <button
                    type="button"
                    title="移除"
                    aria-label={`移除 ${p}`}
                    onClick={() => save({ process_blacklist: cfg.process_blacklist.filter((x) => x !== p) })}
                    className="p-1 text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                  >
                    <CloseIcon className="w-3.5 h-3.5" />
                  </button>
                </span>
              ))}
              <form onSubmit={add}>
                <input aria-label="加一个程序" spellCheck={false} value={program} onChange={(e) => setProgram(e.target.value)} placeholder="加一个，比如 Code.exe" className="ui-input !w-[200px]" />
              </form>
            </div>
          </Group>
        )}

        <Group title="翻译" value={`${labelOf(LANGUAGES, cfg.default_target_lang)}，${labelOf(ENGINES, cfg.engine_priority)}`}>
          <Row title="翻译成" desc={cfg.default_target_lang === "auto" ? "中文译成英文，其他译成中文" : undefined}>
            <Choice label="翻译成" value={cfg.default_target_lang} options={LANGUAGES} onChange={(default_target_lang) => save({ default_target_lang })} />
          </Row>
          <Row title="翻译引擎" desc={cfg.engine_priority === "stable" ? "两家同时译，谁先好用谁的；都连不上就用轻量档模型" : "连不上时自动换另一家"}>
            <button type="button" disabled={check === "busy"} onClick={test} className="ui-link on-point pr-2 text-ui">
              {check === "busy" ? "正在测试" : "测一下能不能用"}
            </button>
            <Choice label="翻译引擎" value={cfg.engine_priority} options={ENGINES} onChange={(engine_priority) => save({ engine_priority })} />
          </Row>
          {check && check !== "busy" && (
            <>
              <Row title="Google" state={check.google_detail} tone={check.google_ok ? "muted" : "danger"} />
              <Row title="Microsoft" state={check.microsoft_detail} tone={check.microsoft_ok ? "muted" : "danger"} />
            </>
          )}
        </Group>
      </Panel>
    </>
  );
}
