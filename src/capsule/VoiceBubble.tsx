import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../shared/ipc";
import { CloseIcon } from "../shared/icons";
import { speechText, useVoice } from "../shared/useVoice";

/** Lines the chat protocol uses for actions; they are not part of the answer. */
function visibleReply(text: string): string {
  return text
    .split("\n")
    .filter((l) => !/^(AGENT|REMIND|INFO|ACTION|NOTE|JSON):/.test(l.trim().replace(/^`+/, "")))
    .join("\n")
    .replace(/```[\s\S]*?```/g, "")
    .trim();
}

const HIDE_AFTER_MS = 9000;

function Bars({ level }: { level: number }) {
  // Five bars shaped like a voice meter, scaled by the live microphone level.
  const shape = [0.45, 0.8, 1, 0.7, 0.4];
  return (
    <span className="inline-flex items-center gap-[2px] h-3" aria-hidden="true">
      {shape.map((k, i) => (
        <span
          key={i}
          className="w-[3px] rounded-full bg-[#60a5fa] transition-[height] duration-75"
          style={{ height: `${Math.max(3, Math.round(12 * Math.min(1, 0.15 + level * k)))}px` }}
        />
      ))}
    </span>
  );
}

/**
 * The orb's voice bubble: what the user is saying while they say it, then the answer, read
 * aloud. Shown for requests made while the panel is closed; a click opens the conversation.
 */
export function VoiceBubble({ onHeight }: { onHeight: (h: number | null) => void }) {
  const voice = useVoice();
  const [reply, setReply] = useState("");
  const [answering, setAnswering] = useState(false);
  const [visible, setVisible] = useState(false);
  const [hover, setHover] = useState(false);
  const sessionRef = useRef<string | null>(null);
  const replyRef = useRef("");
  const hideTimer = useRef<number | null>(null);
  const boxRef = useRef<HTMLDivElement | null>(null);

  const clearHide = () => {
    if (hideTimer.current) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  };
  const scheduleHide = (ms = HIDE_AFTER_MS) => {
    clearHide();
    hideTimer.current = window.setTimeout(() => setVisible(false), ms);
  };

  // Follow one request: the panel takes over requests made while it is open.
  useEffect(() => {
    if (voice.target !== "assistant" || voice.phase === "off") return;
    if (voice.phase === "final" && voice.deliver !== "orb") {
      setVisible(false);
      return;
    }
    if (voice.phase === "listening" || voice.phase === "thinking") {
      clearHide();
      setVisible(true);
      setReply("");
      replyRef.current = "";
      setAnswering(false);
      sessionRef.current = null;
    } else if (voice.phase === "final") {
      sessionRef.current = voice.sessionId ?? null;
      setAnswering(true);
      setVisible(true);
    } else if (voice.phase === "error") {
      setVisible(true);
      scheduleHide(3500);
    } else if (voice.phase === "idle") {
      setVisible(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voice.seq]);

  useEffect(() => {
    const unStream = api.onChatStream((ev) => {
      if (!sessionRef.current || ev.session_id !== sessionRef.current) return;
      if (ev.reset) replyRef.current = "";
      if (ev.delta) replyRef.current += ev.delta;
      if (ev.done) {
        setAnswering(false);
        if (ev.error) {
          replyRef.current = ev.error;
        } else {
          const shown = visibleReply(replyRef.current);
          if (shown) api.voiceSpeak(speechText(shown)).catch(() => {});
        }
        scheduleHide();
      }
      setReply(replyRef.current);
    });
    // Work the agent must do goes to the panel, where the approval card is.
    const unAgent = api.onAgentRequest((req) => {
      if (sessionRef.current && req.session_id === sessionRef.current) {
        setVisible(false);
        api.togglePanel("chat").catch(() => {});
      }
    });
    return () => {
      unStream.then((fn) => fn());
      unAgent.then((fn) => fn());
      clearHide();
    };
  }, []);

  useLayoutEffect(() => {
    if (!visible || !boxRef.current) {
      onHeight(null);
      return;
    }
    const el = boxRef.current;
    const report = () => onHeight(Math.ceil(el.getBoundingClientRect().height));
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, [visible, onHeight]);

  if (!visible) return null;

  const listening = voice.phase === "listening";
  const shownReply = visibleReply(reply);
  const status = listening
    ? voice.hold
      ? "松开就发送"
      : voice.text
        ? "说完停一下就发送"
        : "在听"
    : voice.phase === "thinking"
      ? "正在识别"
      : answering && !shownReply
        ? "正在想"
        : null;

  const dismiss = () => {
    setVisible(false);
    clearHide();
    api.voiceStopSpeaking().catch(() => {});
    if (listening || voice.phase === "thinking") api.voiceCancel().catch(() => {});
  };

  return (
    <div
      ref={boxRef}
      onMouseEnter={() => {
        setHover(true);
        clearHide();
      }}
      onMouseLeave={() => {
        setHover(false);
        if (!listening && !answering && voice.phase !== "thinking") scheduleHide(4000);
      }}
      className="orb-surface orb-pop w-full rounded-[12px] text-zinc-100"
    >
      <div className="flex items-start gap-2 pl-3 pr-1.5 pt-2">
        <div
          role="button"
          tabIndex={0}
          onClick={() => {
            if (sessionRef.current) {
              setVisible(false);
              api.togglePanel("chat").catch(() => {});
            }
          }}
          className={`min-w-0 flex-1 pb-2 ${sessionRef.current ? "cursor-pointer" : ""}`}
        >
          {status && (
            <div className="h-4 flex items-center gap-1.5 text-[11px] text-zinc-400">
              {listening ? <Bars level={voice.level} /> : <span className="voice-dots" aria-hidden="true" />}
              <span>{status}</span>
            </div>
          )}
          {voice.phase === "error" ? (
            <div className="text-[12.5px] leading-snug text-zinc-300">{voice.text}</div>
          ) : (
            voice.text && (
              <div
                className={`leading-snug line-clamp-3 ${
                  shownReply ? "text-[11.5px] text-zinc-400" : "text-[13px] text-zinc-50"
                } ${status ? "mt-1" : ""}`}
              >
                {voice.text}
              </div>
            )
          )}
          {shownReply && (
            <div className="mt-1.5 pt-1.5 border-t border-white/10 text-[12.5px] leading-relaxed text-zinc-50 line-clamp-5">
              {shownReply}
            </div>
          )}
          {shownReply && !answering && hover && (
            <div className="mt-1 text-[10.5px] text-zinc-500">点开看完整对话</div>
          )}
        </div>
        <button
          type="button"
          title="关闭"
          onClick={dismiss}
          className="w-6 h-6 shrink-0 rounded-full flex items-center justify-center text-zinc-500 hover:text-zinc-200 hover:bg-white/10 cursor-pointer"
        >
          <CloseIcon className="w-3 h-3" />
        </button>
      </div>
    </div>
  );
}
