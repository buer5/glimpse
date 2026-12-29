import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../shared/ipc";
import { isTauriRuntime } from "../shared/lifePreview";
import { CloseIcon, MicIcon } from "../shared/icons";
import type { ControlRunSnapshot, ControlRunStatus, ControlSafetyTier, Lesson, RecordingView } from "../shared/types";
import { serveLivePeer } from "./livePeer";
import { SkydiveDemo } from "./SkydiveDemo";
import { loadSounds, play } from "./sounds";
import { SkydiveOrbCanvas } from "./SkydiveOrbCanvas";

function SendArrowIcon({ className = "w-[13px] h-[13px]" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="none" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round">
      <path d="M8 12.5V3.5M4 7.5 8 3.5l4 4" />
    </svg>
  );
}

function RecordIcon() {
  return (
    <svg viewBox="0 0 16 16" className="w-[14px] h-[14px]" fill="none" stroke="currentColor" strokeWidth="1.4" aria-hidden="true">
      <circle cx="8" cy="8" r="5.75" />
      <circle cx="8" cy="8" r="2.5" fill="currentColor" stroke="none" />
    </svg>
  );
}

function StopCircleButton({
  title,
  onClick,
}: {
  title: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      title={title}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className="w-[21px] h-[21px] rounded-full bg-[#f4f4f5] hover:bg-white text-[#1c1c1e] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
    >
      <span className="w-[7.5px] h-[7.5px] rounded-[1.8px] bg-[#1c1c1e]" />
    </button>
  );
}

const PILL =
  "rounded-full bg-[#2e2e32] border border-white/[0.08] shadow-[0_10px_30px_rgba(0,0,0,0.34),inset_0_1px_0_rgba(255,255,255,0.06)]";

const WORKING: ReadonlySet<ControlRunStatus> = new Set(["running", "paused_takeover", "waiting_approval"]);
const ENDED: ReadonlySet<ControlRunStatus> = new Set([
  "completed",
  "failed",
  "stopped",
  "aborted_kill_switch",
  "blocked_privacy",
  "asking",
]);

function CloseButton({ onClick }: { onClick: () => void }) {
  return (
    <button
      type="button"
      title="关闭 Skydive"
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className="absolute -top-1.5 -right-1.5 z-20 w-[18px] h-[18px] rounded-full bg-[#3C3C3C] hover:bg-[#4E4E4E] border border-white/[0.1] text-[#E6E6E6] flex items-center justify-center cursor-pointer shadow-[0_2px_6px_rgba(0,0,0,0.45)] transition-transform active:scale-90"
    >
      <CloseIcon className="w-2.5 h-2.5" />
    </button>
  );
}

function SendButton({ title = "发送" }: { title?: string }) {
  return (
    <button
      type="submit"
      title={title}
      onMouseDown={(e) => e.stopPropagation()}
      className="w-[21px] h-[21px] rounded-full bg-[#f4f4f5] hover:bg-white text-[#1c1c1e] flex items-center justify-center cursor-pointer shrink-0 transition-transform active:scale-90"
    >
      <SendArrowIcon className="w-[12px] h-[12px]" />
    </button>
  );
}

/** The cloud with its capsule: Skydive listening, or working. `detached` when the cursor is out of the cloud. */
function Cloud({ detached, children }: { detached: boolean; children: ReactNode }) {
  return (
    <div className="flex flex-col items-center">
      <div className="-mt-3 -mb-[19px] z-10 pointer-events-none">
        <SkydiveOrbCanvas size={92} detached={detached} />
      </div>
      {children}
    </div>
  );
}

/** Switches between showing how and doing it, also while it works. */
function TierButton({ tier, onClick }: { tier: ControlSafetyTier; onClick: () => void }) {
  const isGuide = tier === "dry_run";
  return (
    <button
      type="button"
      title={isGuide ? "Guide：画在屏幕上，教你自己做。点一下换成直接做" : "Drive：直接动手。点一下换成教你自己做"}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className={`h-[18px] px-1.5 rounded-full text-[10px] font-medium shrink-0 cursor-pointer transition-colors ${
        isGuide ? "bg-[#2563EB]/25 text-[#93C5FD]" : "bg-white/10 text-[#D1D1D1] hover:text-white"
      }`}
    >
      {isGuide ? "Guide" : "Drive"}
    </button>
  );
}

/** What it is doing now, and the way to stop it. A click on the words turns them into a box to add something. */
function WorkingPill({
  words,
  tier,
  onAdd,
  onToggleTier,
  onStop,
}: {
  words: string;
  tier: ControlSafetyTier;
  onAdd: (text: string) => void;
  onToggleTier: () => void;
  onStop: () => void;
}) {
  const [adding, setAdding] = useState(false);
  const [text, setText] = useState("");
  const send = () => {
    if (text.trim()) onAdd(text.trim());
    setText("");
    setAdding(false);
  };
  return (
    <div className={`h-[34px] pl-[13px] pr-[6px] flex items-center gap-2 ${PILL}`}>
      {adding ? (
        <form
          className="flex items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            send();
          }}
        >
          <input
            autoFocus
            aria-label="补充一句"
            value={text}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setAdding(false)}
            onBlur={() => !text.trim() && setAdding(false)}
            placeholder="补充一句"
            className="w-[190px] bg-transparent text-[13px] text-[#e4e4e7] placeholder:text-white/50 focus:outline-none"
          />
          {text.trim() && <SendButton />}
        </form>
      ) : (
        <button
          type="button"
          title="点一下补充要求"
          onMouseDown={(e) => e.stopPropagation()}
          onClick={() => setAdding(true)}
          className="min-w-[58px] max-w-[250px] truncate text-left text-[13px] font-medium tracking-[-0.01em] text-[#f4f4f5] cursor-text"
        >
          <span key={words} className="words-in">
            {words}
          </span>
        </button>
      )}
      {!adding && <TierButton tier={tier} onClick={onToggleTier} />}
      <StopCircleButton title="停下（连按两次 Esc 也行）" onClick={onStop} />
    </div>
  );
}

/** A round button without a ground of its own, for the end of the bar. */
function BareButton({ title, onClick, children }: { title: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      title={title}
      onMouseDown={(e) => e.stopPropagation()}
      onClick={onClick}
      className="w-6 h-6 rounded-full text-[#f4f4f5]/85 hover:text-white flex items-center justify-center cursor-pointer shrink-0 transition-colors"
    >
      {children}
    </button>
  );
}

/** What was taken down so far, and the way to end it. */
function RecordingPill({ recording, onStop }: { recording: RecordingView; onStop: () => void }) {
  return (
    <div className={`h-[34px] max-w-[320px] pl-[15px] pr-[6px] flex items-center gap-2 ${PILL}`}>
      <span className="shrink-0 text-[13px] font-medium tracking-[-0.01em] text-[#f4f4f5]">
        {recording.steps > 0 ? `录了 ${recording.steps} 步` : "做一遍给我看"}
      </span>
      {recording.last && <span className="min-w-0 truncate text-[12px] text-white/60">{recording.last}</span>}
      <StopCircleButton title="录完了" onClick={onStop} />
    </div>
  );
}

/** A recording that was just made gets its name. */
function NamePill({ lesson, onName }: { lesson: Lesson; onName: (name: string) => void }) {
  const [name, setName] = useState("");
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        onName(name.trim() || lesson.name);
      }}
      className={`w-[264px] h-[34px] pl-[15px] pr-[6px] flex items-center gap-1.5 ${PILL}`}
    >
      <input
        autoFocus
        aria-label="录制的名字"
        value={name}
        maxLength={40}
        onChange={(e) => setName(e.target.value)}
        placeholder={`${lesson.steps.length} 步录好了，起个名字`}
        className="flex-1 min-w-0 bg-transparent text-[13px] text-[#e4e4e7] placeholder:text-white/50 focus:outline-none"
      />
      <SendButton title="存下" />
    </form>
  );
}

/** Words below the bar: what was heard, how it ended, what it asks. */
function Bubble({ text, bad, onDismiss }: { text: string; bad?: boolean; onDismiss?: () => void }) {
  return (
    <div
      onMouseDown={(e) => e.stopPropagation()}
      className={`relative mt-1.5 max-w-[320px] px-3.5 py-2 rounded-[16px] border text-[12px] leading-[1.55] shadow-[0_6px_18px_rgba(0,0,0,0.4)] select-text cursor-text ${
        bad ? "bg-[#3a1f22] border-[#f87171]/35 text-[#fecaca]" : "bg-[#2e2e32] border-white/[0.1] text-[#f4f4f5]"
      } ${onDismiss ? "pr-8" : ""}`}
    >
      <div className="max-h-[150px] overflow-y-auto whitespace-pre-wrap break-words">{text}</div>
      {onDismiss && (
        <button
          type="button"
          title="收起"
          onClick={onDismiss}
          className="absolute top-1.5 right-1.5 w-5 h-5 rounded-full text-white/60 hover:text-white flex items-center justify-center cursor-pointer"
        >
          <CloseIcon className="w-2.5 h-2.5" />
        </button>
      )}
    </div>
  );
}

export function SkydiveBarCanvas({
  snap,
  goalInput,
  recognizedText,
  err,
  tier = "guarded_auto",
  resting,
  pointerOut,
  onGoalInputChange,
  onSubmit,
  onAdd,
  onToggleVoice,
  onToggleTier,
  onStop,
  onClose,
  onApproval,
  onDismiss,
  onMouseDown,
  recording,
  named,
  lessons = [],
  onRecord,
  onRecorded,
  onName,
  onLesson,
}: {
  snap: ControlRunSnapshot | null;
  goalInput: string;
  recognizedText?: string;
  err?: string;
  tier?: ControlSafetyTier;
  /** The last task ended a moment ago and its result has moved below the bar. */
  resting: boolean;
  /** The pointer has left the cloud and is somewhere on the screen. */
  pointerOut: boolean;
  onGoalInputChange: (val: string) => void;
  onSubmit: () => void;
  onAdd: (text: string) => void;
  onToggleVoice: () => void;
  onToggleTier: () => void;
  onStop: () => void;
  onClose: () => void;
  onApproval: (approved: boolean, touched: boolean) => void;
  onDismiss: () => void;
  onMouseDown?: (e: React.MouseEvent) => void;
  recording?: RecordingView;
  /** Was just recorded and waits for its name. */
  named?: Lesson | null;
  lessons?: Lesson[];
  onRecord?: () => void;
  onRecorded?: () => void;
  onName?: (name: string) => void;
  onLesson?: (name: string) => void;
}) {
  const [focused, setFocused] = useState(false);
  const status = snap?.status ?? "idle";
  const working = WORKING.has(status);
  const ended = ENDED.has(status);
  const own = snap?.source !== "agent_tool";
  const listening = Boolean(snap?.voice_listening) && !working;
  // The end of a task is read off the cloud first; an own result then stays below the bar.
  const landing = ended && !resting && !listening && (status !== "asking" || !own);
  const result = own && ended && !landing && snap?.message ? snap.message : "";
  // Whatever there is to tell stands below the bar; the cloud only says that it is over.
  const over = status === "completed" ? "做完了" : snap?.message;
  const typed = goalInput.trim().toLowerCase();
  const offered = focused && status !== "asking" ? lessons.filter((l) => l.name.toLowerCase().includes(typed)).slice(0, 5) : [];
  const idle = !working && !landing && !listening && !recording?.on && !named;

  return (
    <div onMouseDown={onMouseDown} className="w-max pt-2 px-2 pb-3 flex flex-col items-center select-none cursor-grab">
      {working || landing ? (
        <div className="relative">
          <Cloud detached={pointerOut}>
            {working ? (
              <WorkingPill
                words={snap?.message || snap?.goal || ""}
                tier={snap?.safety_tier ?? tier}
                onAdd={onAdd}
                onToggleTier={onToggleTier}
                onStop={onStop}
              />
            ) : (
              <div className={`h-[34px] max-w-[300px] px-[15px] flex items-center ${PILL}`}>
                <span className="truncate text-[13px] font-medium tracking-[-0.01em] text-[#f4f4f5]">{over}</span>
              </div>
            )}
          </Cloud>
        </div>
      ) : listening ? (
        <div className="relative">
          <CloseButton onClick={onClose} />
          <Cloud detached={false}>
            <div className={`h-[34px] min-w-[104px] pl-[13px] pr-[6px] flex items-center justify-between gap-2 ${PILL}`}>
              <span className="text-[13px] font-medium tracking-[-0.01em] text-[#f4f4f5] whitespace-nowrap">Listening</span>
              <StopCircleButton title="停止监听" onClick={onStop} />
            </div>
          </Cloud>
        </div>
      ) : recording?.on ? (
        <RecordingPill recording={recording} onStop={() => onRecorded?.()} />
      ) : named ? (
        <NamePill lesson={named} onName={(name) => onName?.(name)} />
      ) : (
        <div className="relative">
          <form
            onSubmit={(e) => {
              e.preventDefault();
              onSubmit();
            }}
            className={`w-[264px] h-[34px] pl-[15px] pr-[8px] hover:bg-[#35353a] flex items-center gap-1.5 transition-colors duration-200 ${PILL}`}
          >
            <input
              aria-label="Control computer"
              value={goalInput}
              onChange={(e) => onGoalInputChange(e.target.value)}
              onFocus={() => setFocused(true)}
              onBlur={() => setFocused(false)}
              placeholder={status === "asking" ? "回答它" : "Control computer"}
              className="flex-1 min-w-0 bg-transparent text-[13px] text-[#e4e4e7] placeholder:text-white/50 focus:outline-none"
            />
            <TierButton tier={tier} onClick={onToggleTier} />
            {goalInput.trim() ? (
              <SendButton />
            ) : (
              <span className="flex items-center -mr-0.5">
                {status !== "asking" && (
                  <BareButton title="录一遍操作，以后照着做" onClick={() => onRecord?.()}>
                    <RecordIcon />
                  </BareButton>
                )}
                <BareButton title="用说的" onClick={onToggleVoice}>
                  <MicIcon className="w-[14px] h-[14px]" />
                </BareButton>
              </span>
            )}
          </form>
          <CloseButton onClick={onClose} />
        </div>
      )}

      {status === "waiting_approval" && snap?.pending_approval ? (
        <div className="mt-1.5 w-[300px] pl-3.5 pr-2 py-2 rounded-[18px] bg-[#2e2e32] border border-white/[0.12] shadow-[0_6px_20px_rgba(0,0,0,0.45)] flex items-center gap-3">
          <span className="min-w-0 flex-1 text-[12px] leading-[1.45] text-white">
            <span className="block truncate" title={snap.pending_approval.action}>
              {snap.pending_approval.action}
            </span>
            <span className="block text-white/60">{snap.pending_approval.reason}</span>
          </span>
          <span className="flex items-center gap-1.5 shrink-0">
            {([false, true] as const).map((yes) => (
              <button
                key={String(yes)}
                type="button"
                onMouseDown={(e) => e.stopPropagation()}
                onClick={(e) => onApproval(yes, ["touch", "pen"].includes((e.nativeEvent as PointerEvent).pointerType))}
                className={`h-6 px-2.5 rounded-full text-[11.5px] cursor-pointer ${
                  yes ? "bg-[#f4f4f5] hover:bg-white font-medium text-[#1c1c1e]" : "bg-[#4A4A4E] hover:bg-[#5A5A5E] text-[#ECECEE]"
                }`}
              >
                {yes ? "允许" : "拒绝"}
              </button>
            ))}
          </span>
        </div>
      ) : err ? (
        <Bubble text={err} bad onDismiss={onDismiss} />
      ) : result ? (
        <Bubble text={result} bad={status === "failed" || status === "blocked_privacy"} onDismiss={onDismiss} />
      ) : (
        recognizedText && !landing && <Bubble text={recognizedText} />
      )}
      {idle && offered.length > 0 && (
        <ul aria-label="录好的操作" className="mt-1.5 w-[248px] p-1 rounded-[16px] bg-[#2e2e32] border border-white/[0.1] shadow-[0_6px_18px_rgba(0,0,0,0.4)]">
          {offered.map((l) => (
            <li key={l.id}>
              <button
                type="button"
                // The box would lose the keyboard, and with it this list, before the click.
                onMouseDown={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                }}
                onClick={() => onLesson?.(l.name)}
                className="w-full h-[30px] px-2.5 rounded-[12px] flex items-center gap-2 text-left cursor-pointer hover:bg-white/[0.08]"
              >
                <span className="min-w-0 flex-1 truncate text-[12.5px] text-[#f4f4f5]">{l.name}</span>
                <span className="shrink-0 text-[11.5px] tabular-nums text-white/50">{l.steps.length} 步</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function SkydiveBarApp() {
  const inTauri = isTauriRuntime();
  const [snap, setSnap] = useState<ControlRunSnapshot | null>(null);
  const [tier, setTier] = useState<ControlSafetyTier>("guarded_auto");
  /** How it drives when it does: some want to be asked at every step. */
  const drive = useRef<ControlSafetyTier>("guarded_auto");
  const [goalInput, setGoalInput] = useState("");
  const [recognizedText, setRecognizedText] = useState("");
  const [err, setErr] = useState("");
  const [resting, setResting] = useState(true);
  const [pointerOut, setPointerOut] = useState(false);
  const [recording, setRecording] = useState<RecordingView>({ on: false, steps: 0, last: "" });
  const [named, setNamed] = useState<Lesson | null>(null);
  const [lessons, setLessons] = useState<Lesson[]>([]);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!inTauri) return;
    api.getUseApiConfig().then((u) => setTier(u.safety_tier)).catch(() => {});
    api.getComputerUseStatus().then(setSnap).catch(() => {});
    const un = api.onComputerUse(setSnap);
    const unPointer = api.onPointerOut(setPointerOut);
    const load = () => void api.listLessons().then(setLessons).catch(() => {});
    api.recordingState().then(setRecording).catch(() => {});
    load();
    const unRecording = api.onRecording((view) => {
      setRecording(view);
      if (view.on) setNamed(null);
    });
    // Recordings are named and deleted in the big window too.
    window.addEventListener("focus", load);
    const unVoice = api.onSkydiveVoice((ev) => {
      if (ev.phase === "error") setErr(ev.text);
      else if (ev.text.trim()) setRecognizedText(ev.text.trim());
    });
    return () => {
      un.then((f) => f());
      unPointer.then((f) => f());
      unRecording.then((f) => f());
      window.removeEventListener("focus", load);
      unVoice.then((f) => f());
    };
  }, [inTauri]);

  useEffect(() => (inTauri ? serveLivePeer() : undefined), [inTauri]);

  const status = snap?.status ?? "idle";
  useEffect(() => {
    if (WORKING.has(status)) {
      setResting(false);
      setRecognizedText("");
      setErr("");
      return;
    }
    const t = window.setTimeout(() => setResting(true), snap?.source === "agent_tool" ? 3400 : 1400);
    return () => window.clearTimeout(t);
  }, [status, snap?.run_id, snap?.source]);

  const listening = Boolean(snap?.voice_listening);
  const heard = useRef(false);
  useEffect(() => {
    if (heard.current === listening) return;
    heard.current = listening;
    void loadSounds().then(() => play(listening ? "connect" : "disconnect"));
  }, [listening]);

  // The window is as large as what it shows, so that it covers nothing else.
  useLayoutEffect(() => {
    if (!inTauri || !box.current) return;
    const el = box.current;
    const fit = () => void api.resizeSkydiveBar(el.offsetWidth, el.offsetHeight).catch(() => {});
    fit();
    const watch = new ResizeObserver(fit);
    watch.observe(el);
    return () => watch.disconnect();
  }, [inTauri]);

  if (!inTauri) {
    return <SkydiveDemo />;
  }

  const send = async (goal: string) => {
    setErr("");
    try {
      setSnap(await api.startComputerUseWithTier(goal, tier));
      setGoalInput("");
    } catch (e) {
      setErr(String(e));
    }
  };

  const toggleVoice = async () => {
    setErr("");
    try {
      const active = await api.toggleControlVoice();
      setSnap((prev) => (prev ? { ...prev, voice_listening: active } : prev));
    } catch (e) {
      setErr(String(e));
    }
  };

  const toggleTier = () => {
    const now = WORKING.has(status) ? (snap?.safety_tier ?? tier) : tier;
    if (now !== "dry_run") drive.current = now;
    const next = now === "dry_run" ? drive.current : "dry_run";
    api
      .setControlSafetyTier(next)
      .then(() => setTier(next))
      .catch((e) => setErr(String(e)));
  };

  const stop = async () => {
    if (WORKING.has(status)) await api.abortComputerUseTask().catch(() => {});
    else if (snap?.voice_listening) await api.toggleControlVoice(false).catch(() => {});
  };

  const attempt = async (work: () => Promise<void>) => {
    setErr("");
    try {
      await work();
    } catch (e) {
      setErr(String(e));
    }
  };
  const nameIt = (lesson: Lesson, name: string) =>
    attempt(async () => {
      if (name !== lesson.name) await api.saveLesson(lesson.id, name, lesson.steps);
      setNamed(null);
      setLessons(await api.listLessons());
      setRecognizedText(`存好了，在这里打「${name}」就照着做`);
    });

  const startDrag = (e: React.MouseEvent) => {
    if ((e.target as HTMLElement).closest("button, input")) return;
    void getCurrentWindow().startDragging();
  };

  return (
    <div ref={box} className="w-max mx-auto">
      <SkydiveBarCanvas
        snap={snap}
        goalInput={goalInput}
        recognizedText={recognizedText}
        err={err}
        tier={tier}
        resting={resting}
        pointerOut={pointerOut}
        onGoalInputChange={setGoalInput}
        onSubmit={() => goalInput.trim() && void send(goalInput.trim())}
        onAdd={(text) => void send(text)}
        onToggleVoice={() => void toggleVoice()}
        onToggleTier={toggleTier}
        onStop={() => void stop()}
        onClose={() => void api.closeSkydiveMode()}
        onApproval={(ok, touched) => void api.respondComputerUseApproval(ok, touched).catch((e) => setErr(String(e)))}
        onDismiss={() => {
          // Closing its question drops it, so what is typed next is a task of its own.
          if (!err && status === "asking") void api.abortComputerUseTask();
          setErr("");
          setSnap((prev) => (prev ? { ...prev, message: "" } : prev));
        }}
        onMouseDown={startDrag}
        recording={recording}
        named={named}
        lessons={lessons}
        onRecord={() => {
          setRecognizedText("");
          void attempt(api.startRecording);
        }}
        onRecorded={() => void attempt(async () => setNamed(await api.stopRecording()))}
        onName={(name) => named && void nameIt(named, name)}
        onLesson={(name) => {
          setGoalInput("");
          void attempt(() => api.runLesson(name));
        }}
      />
    </div>
  );
}
