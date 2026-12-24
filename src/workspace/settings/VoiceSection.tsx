import { useEffect, useState } from "react";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api } from "../../shared/ipc";
import type { MicCalibrationResult, VoiceConfigPayload, VoiceModelEntry } from "../../shared/types";
import { KOKORO_SPEAKERS, TECH_LEXICON_PACKS, TTS_SPEEDS } from "../../shared/v180Preview";
import { Choice, ConfirmDelete } from "../../shared/menu";
import { Group, Heading, inUnit, Note, NumberField, Panel, Row, TextField, Toggle, type Preset } from "./fields";
import { useVoice } from "./stored";

const SENSITIVITY = [
  { id: "strict", label: "少误唤醒" },
  { id: "balanced", label: "均衡" },
  { id: "sensitive", label: "更灵敏" },
] as const;
type Sensitivity = (typeof SENSITIVITY)[number]["id"];

const FOLLOW_UP: readonly Preset[] = [{ value: 0, label: "不听" }, ...inUnit("秒", [4, 6, 10])];
const SPEEDS: readonly Preset[] = TTS_SPEEDS.map((value) => ({ value, label: `${value}×` }));

const REPLY = [
  { id: "speak", label: "念出来" },
  { id: "silent", label: "只显示字幕" },
  { id: "off", label: "都不要" },
] as const;

const SPEAKERS: readonly { id: string; label: string; hint: string }[] = [
  { id: "zh-CN-XiaoxiaoNeural", label: "晓晓", hint: "云端" },
  { id: "zh-CN-YunxiNeural", label: "云希", hint: "云端" },
  { id: "zh-CN-XiaoyiNeural", label: "晓伊", hint: "云端" },
  { id: "local", label: "本机模型", hint: "不可用时换系统音" },
  { id: "sapi", label: "Windows 系统音", hint: "不联网" },
];

const ROUTE: Record<string, string> = { cloud: "云端语音", local: "本机模型", sapi: "系统音" };
const DEFAULT_MIC = "系统默认";

const ACTIVE = { asr: "active_asr_id", kws: "active_kws_id", tts: "active_tts_id" } as const;
const MODEL_KINDS = [
  { kind: "asr", label: "听懂你说的话" },
  { kind: "kws", label: "听唤醒词" },
  { kind: "tts", label: "朗读" },
] as const;

/** Talking to Glimpse and being answered aloud, and the models on this computer that do it. */
export function VoiceSection() {
  const { voice, setVoice, error, setError, update } = useVoice();
  const [progress, setProgress] = useState<Record<string, number>>({});
  const [mics, setMics] = useState<string[]>([]);
  const [heard, setHeard] = useState<MicCalibrationResult | null>(null);
  const [busy, setBusy] = useState<"mic" | "move" | null>(null);

  useEffect(() => {
    api.listMicDevices().then(setMics).catch(() => {});
    const un = api.onVoiceDownload((ev) => {
      setProgress(({ [ev.model_id]: _, ...rest }) => (ev.done ? rest : { ...rest, [ev.model_id]: ev.pct }));
      if (!ev.done) return;
      if (ev.error) setError(ev.error);
      api.getVoiceStatus().then(setVoice).catch(() => {});
    });
    return () => {
      un.then((fn) => fn());
    };
  }, [setError, setVoice]);

  if (!voice) return error ? <Note>{error}</Note> : null;
  const c = voice.config;
  const save = (patch: Partial<VoiceConfigPayload>) => void update(patch);
  const fail = (e: unknown) => setError(String(e));

  const reply = !c.speak_replies ? "off" : c.silent_subtitle ? "silent" : "speak";
  const speaker = c.tts_voice || SPEAKERS[0].id;
  const speed = Number((c.tts_speed ?? 1).toFixed(2));
  const route = voice.tts_route && ROUTE[voice.tts_route.last_route];
  const rules = c.lexicon_rules ?? "";

  const has = (id: string) => voice.installed_ids.includes(id);
  const asr = voice.catalog.find((m) => m.id === c.active_asr_id);
  const pctOf = (id: string): number | undefined => progress[id] ?? voice.active_downloads?.[id];
  const coming = voice.catalog.find((m) => pctOf(m.id) !== undefined);
  const inUse = voice.catalog.filter((m) => has(m.id) && c[ACTIVE[m.kind]] === m.id);

  const preview = async () => {
    await api.voicePreviewTts("你好，我是 Glimpse，随时帮你。").catch(fail);
    // Which voice it really was is known once it has begun.
    window.setTimeout(() => void api.getVoiceStatus().then(setVoice).catch(() => {}), 900);
  };
  const listen = () => {
    setBusy("mic");
    api
      .calibrateMicrophone(c.mic_device ?? "")
      .then(setHeard)
      .catch(fail)
      .finally(() => setBusy(null));
  };
  const moveModels = async () => {
    const picked = await openDialog({ directory: true, multiple: false, defaultPath: c.model_dir, title: "选择语音模型放在哪" });
    if (typeof picked !== "string") return;
    setBusy("move");
    api
      .migrateVoiceModels(picked)
      .then(setVoice)
      .catch(fail)
      .finally(() => setBusy(null));
  };
  const download = (id: string) => {
    setProgress((p) => ({ ...p, [id]: 0 }));
    api
      .downloadVoiceModel(id)
      .then(setVoice)
      .catch((e) => {
        setProgress(({ [id]: _, ...rest }) => rest);
        fail(e);
      });
  };
  const fetching = (m: VoiceModelEntry, look = "ui-btn") => {
    const pct = pctOf(m.id);
    return pct === undefined ? (
      <button type="button" onClick={() => download(m.id)} className={look}>
        {has(m.id) ? "更新" : `下载 ${m.size_mb} MB`}
      </button>
    ) : (
      <span className="font-mono-num text-ui text-[var(--accent-text)]">{pct}%</span>
    );
  };

  return (
    <>
      {error && <Note>{error}</Note>}
      <Panel>
        {!has(c.active_asr_id) && (
          <Row title="还没有识别模型" state="装上才能说话，说的话只在这台电脑上识别">
            {asr && fetching(asr, "ui-btn-primary")}
          </Row>
        )}
        <Toggle
          label={c.ptt_hotkey ? `按 ${c.ptt_hotkey} 说话` : "按快捷键说话"}
          desc="按住说，松开发送；轻按一下，说完自动发送"
          checked={c.ptt_enabled}
          onChange={(ptt_enabled) => save({ ptt_enabled })}
        />
        <Row title="答完后接着听" desc="不用再喊一次就能追问">
          <NumberField label="答完后接着听" min={0} max={60} value={c.follow_up_secs ?? 6} onCommit={(n) => save({ follow_up_secs: Math.round(n) })} unit="秒" none="不听" presets={FOLLOW_UP} />
        </Row>
        <Toggle
          label="说到屏幕时看一眼"
          desc="比如“看下屏幕”“这个报错”，会带上当前窗口的截图"
          checked={c.screen_vision_auto ?? true}
          onChange={(screen_vision_auto) => save({ screen_vision_auto })}
        />
        <Toggle label="去掉口头语" desc="嗯、那个、就是说" checked={c.filler_cleanup ?? true} onChange={(filler_cleanup) => save({ filler_cleanup })} />
      </Panel>

      <Panel>
        <Group title="唤醒词" value={c.wake_enabled ? voice.kws_status : "关着"} tone={c.wake_enabled && !voice.kws_running ? "danger" : "muted"}>
          <Toggle
            label="喊一声就能提问"
            state={c.wake_enabled && voice.kws_status}
            tone={voice.kws_running ? "muted" : "danger"}
            checked={c.wake_enabled}
            onChange={(wake_enabled) => save({ wake_enabled })}
          />
          {c.wake_enabled && (
            <>
              <Row title="怎么喊" desc="几个说法用逗号分开">
                <TextField label="唤醒词" value={c.wake_phrases} placeholder="嗨闪念, Hey Glimpse" onCommit={(wake_phrases) => save({ wake_phrases })} className="!w-[320px]" />
              </Row>
              <Row title="灵敏度">
                <Choice label="唤醒的灵敏度" value={c.sensitivity as Sensitivity} options={SENSITIVITY} onChange={(sensitivity) => save({ sensitivity })} />
              </Row>
              <Toggle label="开会或隐私模式时不听" checked={c.auto_pause_in_meeting} onChange={(auto_pause_in_meeting) => save({ auto_pause_in_meeting })} />
            </>
          )}
        </Group>

        <Group
          title="回答"
          value={reply === "speak" ? ["念出来", SPEAKERS.find((s) => s.id === speaker)?.label, `${speed}×`].filter(Boolean).join(" · ") : REPLY.find((r) => r.id === reply)!.label}
        >
          <Row title="语音提问时怎么答">
            <Choice label="语音提问时怎么答" value={reply} options={REPLY} onChange={(next) => save({ speak_replies: next !== "off", silent_subtitle: next === "silent" })} />
          </Row>
          {reply === "speak" && (
            <>
              <Row
                title="声音"
                state={
                  speaker === "local" && !voice.catalog.some((m) => m.kind === "tts" && has(m.id))
                    ? "要先在下面下载一个朗读模型"
                    : route && [`刚才用的是${route}`, voice.tts_route?.fallback_active && voice.tts_route.last_detail].filter(Boolean).join(" · ")
                }
              >
                <button type="button" onClick={() => void preview()} className="ui-link pr-2 text-ui">
                  试听
                </button>
                <Choice label="声音" value={speaker} options={SPEAKERS} onChange={(tts_voice) => save({ tts_voice })} />
              </Row>
              {speaker === "local" && (c.active_tts_id ?? "").includes("kokoro") && (
                <Row title="Kokoro 的音色">
                  <Choice<string> label="Kokoro 的音色" value={c.kokoro_speaker || KOKORO_SPEAKERS[0].id} options={KOKORO_SPEAKERS} onChange={(kokoro_speaker) => save({ kokoro_speaker })} />
                </Row>
              )}
              <Row title="语速">
                <NumberField label="语速" min={0.5} max={2} step={0.05} value={speed} onCommit={(tts_speed) => save({ tts_speed })} unit="×" presets={SPEEDS} />
              </Row>
              <Toggle
                label="边想边念"
                desc="写完第一句就开始"
                checked={c.sentence_streaming_tts ?? true}
                onChange={(sentence_streaming_tts) => save({ sentence_streaming_tts })}
              />
              <Toggle label="你一开口就停下" checked={c.barge_in_enabled ?? true} onChange={(barge_in_enabled) => save({ barge_in_enabled })} />
            </>
          )}
          <Toggle label="消除回声" desc="外放时不会把自己的声音当成你说的话" checked={c.aec_enabled ?? true} onChange={(aec_enabled) => save({ aec_enabled })} />
        </Group>

        <Group title="麦克风" value={c.mic_device || DEFAULT_MIC}>
          <Row title="用哪个" desc={voice.last_asr_ms ? `上次识别用了 ${voice.last_asr_ms} 毫秒` : undefined}>
            <Choice
              label="麦克风"
              value={c.mic_device || DEFAULT_MIC}
              options={[DEFAULT_MIC, ...mics].map((d) => ({ id: d, label: d }))}
              onChange={(mic) => {
                setHeard(null);
                save({ mic_device: mic === DEFAULT_MIC ? "" : mic });
              }}
            />
          </Row>
          <Row
            title="听得清吗"
            state={busy === "mic" ? "正在听，说一句话" : heard && <span title={`底噪 ${heard.noise_floor} · 峰值 ${heard.speech_peak}`}>{`${heard.summary} · 信噪比 ${heard.snr_db} dB`}</span>}
          >
            {heard && heard.recommended_sensitivity !== c.sensitivity && (
              <button type="button" onClick={() => save({ sensitivity: heard.recommended_sensitivity })} className="ui-btn">
                改成推荐的灵敏度
              </button>
            )}
            <button type="button" disabled={busy === "mic"} onClick={listen} className="ui-btn">
              测一下
            </button>
          </Row>
        </Group>

        <Group title="总听错的词" value={rules.trim() ? `${rules.trim().split("\n").length} 条` : "还没有"}>
          <Lexicon rules={rules} onSave={(lexicon_rules) => save({ lexicon_rules })} />
        </Group>

        <Group
          title="语音模型"
          value={coming ? `正在下载 ${coming.name}，${pctOf(coming.id)}%` : voice.outdated_ids.length > 0 ? "有新版本" : inUse.map((m) => m.name).join(" · ") || "还没有下载"}
          tone={coming || voice.outdated_ids.length > 0 ? "accent" : "muted"}
        >
          {MODEL_KINDS.map(({ kind, label }) => (
            <div key={kind} role="group" aria-label={label}>
              <Heading>{label}</Heading>
              {voice.catalog
                .filter((m) => m.kind === kind)
                .map((m) => (
                  <Row key={m.id} title={m.name} desc={m.note}>
                    {!has(m.id) || voice.outdated_ids.includes(m.id) || pctOf(m.id) !== undefined ? (
                      fetching(m)
                    ) : c[ACTIVE[kind]] === m.id ? (
                      <span className="text-ui text-[var(--text-muted)]">在用</span>
                    ) : (
                      <>
                        <span className="on-point">
                          <ConfirmDelete size="sm" label={`删除 ${m.name}`} onConfirm={() => void api.uninstallVoiceModel(m.id).then(setVoice).catch(fail)} />
                        </span>
                        <button type="button" onClick={() => save({ [ACTIVE[kind]]: m.id, ...(kind === "tts" && { tts_voice: "local" }) })} className="ui-link text-ui">
                          用它
                        </button>
                      </>
                    )}
                  </Row>
                ))}
            </div>
          ))}
          <Heading>放在哪</Heading>
          <Row title={busy === "move" ? "正在移动模型" : <span title={c.model_dir}>{c.model_dir}</span>} state={`这个盘还剩 ${(voice.free_mb / 1024).toFixed(1)} GB`}>
            <button type="button" onClick={() => void api.openVoiceModelDir().catch(fail)} className="ui-link on-point pr-2 text-ui">
              打开
            </button>
            <button type="button" disabled={busy === "move"} onClick={() => void moveModels()} className="ui-link text-ui">
              换个位置
            </button>
          </Row>
          <Toggle
            label="15 分钟不用就释放识别模型"
            desc="省约 300 MB 内存，下次说话多等一两秒"
            checked={c.asr_idle_unload}
            onChange={(asr_idle_unload) => save({ asr_idle_unload })}
          />
        </Group>
      </Panel>
    </>
  );
}

/** Words the recogniser keeps getting wrong, and what they should be. */
function Lexicon({ rules, onSave }: { rules: string; onSave: (next: string) => void }) {
  const [draft, setDraft] = useState(rules);
  useEffect(() => setDraft(rules), [rules]);
  return (
    <div className="ui-block">
      <textarea
        aria-label="总听错的词"
        rows={5}
        spellCheck={false}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={() => draft !== rules && onSave(draft)}
        placeholder={"塔里 => Tauri\n每行一条"}
        className="ui-input block font-code"
      />
      <div className="mt-2 flex flex-wrap gap-5 text-ui">
        {TECH_LEXICON_PACKS.map((p) => (
          <button key={p.id} type="button" onClick={() => onSave([draft.trim(), p.rules].filter(Boolean).join("\n"))} className="ui-link">
            {p.label}
          </button>
        ))}
      </div>
    </div>
  );
}
