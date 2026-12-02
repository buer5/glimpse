import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../shared/ipc";
import { CloseIcon } from "../shared/icons";
import { speechText, type VoiceUi } from "../shared/useVoice";

/** Lines the chat protocol uses for actions; they are not part of the answer. */
function visibleReply(text: string): string {
  return text
    .split("\n")
    .filter((l) => !/^(AGENT|REMIND|INFO|ACTION|NOTE|JSON):/.test(l.trim().replace(/^`+/, "")))
    .join("\n")
    .replace(/```[\s\S]*?```/g, "")
    .trim();
}

/** Room the orb takes at the island's bottom-left: the orb plus the island's padding. */
export const ISLAND_PAD = 6;
const HIDE_AFTER_MS = 6000;

/**
 * The orb's voice island. While listening it is a pill growing out of the orb with the words
 * as they are recognised; with an answer it grows upward into a card that keeps the orb in its
 * bottom-left corner. Requests made while the panel is open are shown there instead.
 */
export function VoiceIsland({
  voice,
  orbSize,
  orbMood = "idle",
  onSize,
}: {
  voice: VoiceUi;
  orbSize: number;
  orbMood?: string;
  onSize: (size: { w: number; h: number } | null) => void;
}) {
  const [reply, setReply] = useState("");
  const [answering, setAnswering] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [visible, setVisible] = useState(false);
  const [hover, setHover] = useState(false);
  const sessionRef = useRef<string | null>(null);
  const awaitingRef = useRef(false);
  const replyRef = useRef("");
  const hideTimer = useRef<number | null>(null);
  const boxRef = useRef<HTMLDivElement | null>(null);

  const clearHide = () => {
    if (hideTimer.current) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  };
  const hideIsland = () => {
    clearHide();
    setVisible(false);
    setSpeaking(false);
    awaitingRef.current = false;
    api.voiceEndVisual().catch(() => {});
  };
  const scheduleHide = (ms = HIDE_AFTER_MS) => {
    clearHide();
    hideTimer.current = window.setTimeout(hideIsland, ms);
  };

  useEffect(() => {
    if (voice.target !== "assistant" || voice.phase === "off") return;
    switch (voice.phase) {
      case "listening":
        setSpeaking(false);
        if (!awaitingRef.current && !answering) {
          replyRef.current = "";
          setReply("");
          sessionRef.current = null;
        }
        clearHide();
        setVisible(true);
        break;
      case "thinking":
        awaitingRef.current = true;
        sessionRef.current = null;
        replyRef.current = "";
        setReply("");
        setAnswering(false);
        clearHide();
        setVisible(true);
        break;
      case "final":
        if (voice.deliver !== "orb") {
          hideIsland();
          break;
        }
        sessionRef.current = sessionRef.current ?? voice.sessionId ?? null;
        setAnswering(true);
        setVisible(true);
        break;
      case "error":
        awaitingRef.current = false;
        setAnswering(false);
        setVisible(true);
        scheduleHide(3500);
        break;
      case "idle":
        hideIsland();
        break;
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [voice.seq]);

  useEffect(() => {
    const unBrief = api.onVoiceBrief((ev) => {
      if (!sessionRef.current && awaitingRef.current) sessionRef.current = ev.session_id;
      if (!sessionRef.current || ev.session_id !== sessionRef.current) return;
      awaitingRef.current = false;
      setAnswering(true);
      if (ev.delta) replyRef.current += ev.delta;
      if (ev.done) {
        setAnswering(false);
        if (ev.error) {
          replyRef.current = ev.error;
          if (!hover) scheduleHide(3500);
        } else {
          const shown = visibleReply(replyRef.current);
          if (shown) {
            setSpeaking(true);
            api.voiceSpeak(speechText(shown, 68)).catch(() => setSpeaking(false));
          }
          if (!hover) scheduleHide(HIDE_AFTER_MS + 4000);
        }
      }
      setReply(replyRef.current);
    });
    return () => {
      unBrief.then((fn) => fn());
      clearHide();
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // While the answer is read aloud the island stays; it leaves a while after the voice stops.
  useEffect(() => {
    if (!speaking) return;
    const id = window.setInterval(() => {
      api
        .voiceIsSpeaking()
        .then((on) => {
          if (on) return;
          setSpeaking(false);
          if (!hover) scheduleHide();
        })
        .catch(() => setSpeaking(false));
    }, 400);
    return () => window.clearInterval(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [speaking, hover]);

  useLayoutEffect(() => {
    if (!visible || !boxRef.current) {
      onSize(null);
      return;
    }
    const el = boxRef.current;
    const report = () => {
      const r = el.getBoundingClientRect();
      onSize({ w: Math.ceil(r.width), h: Math.ceil(r.height) });
    };
    report();
    const ro = new ResizeObserver(report);
    ro.observe(el);
    return () => ro.disconnect();
  }, [visible, onSize]);

  if (!visible) return null;

  const listening = voice.phase === "listening";
  const shownReply = visibleReply(reply);
  const expanded = Boolean(shownReply) || voice.phase === "error";
  const orbRoom = orbSize + ISLAND_PAD * 2;
  // Concentric with .orb[data-mood="chat"] (14% of 34px ≈ 4.8px) + ISLAND_PAD (6px) => 11px
  const chatCornerRadius = orbMood === "chat" ? 11 : undefined;

  const dismiss = () => {
    hideIsland();
    api.voiceStopSpeaking().catch(() => {});
    if (listening || voice.phase === "thinking") api.voiceCancel().catch(() => {});
  };
  const openConversation = () => {
    if (!sessionRef.current) return;
    hideIsland();
    api.togglePanel("chat").catch(() => {});
  };

  const status = listening
    ? voice.hold
      ? "松开就发送"
      : "在听"
    : voice.phase === "thinking"
      ? "正在识别"
      : answering && !shownReply
        ? "正在想"
        : speaking
          ? "正在朗读"
          : shownReply
            ? "点开看完整对话"
            : null;

  const closeButton = (
    <button
      type="button"
      title="关闭"
      onClick={(e) => {
        e.stopPropagation();
        dismiss();
      }}
      className="w-7 h-7 shrink-0 rounded-full flex items-center justify-center text-zinc-500 hover:text-zinc-100 hover:bg-white/10 cursor-pointer"
    >
      <CloseIcon className="w-3.5 h-3.5" />
    </button>
  );

  // The pill: one row the height of the orb, text to its right.
  if (!expanded) {
    const line = voice.text;
    return (
      <div
        ref={boxRef}
        onMouseEnter={() => {
          setHover(true);
          clearHide();
        }}
        onMouseLeave={() => setHover(false)}
        onClick={listening ? () => api.voiceFinish().catch(() => {}) : undefined}
        title={listening ? "点击结束说话并发送" : undefined}
        style={{
          height: orbRoom,
          paddingLeft: orbRoom,
          borderBottomLeftRadius: chatCornerRadius,
        }}
        className={`voice-island orb-surface inline-flex items-center gap-2 pr-1.5 rounded-full text-zinc-100 max-w-[300px] ${
          listening ? "cursor-pointer" : ""
        }`}
      >
        {listening && (
          <span className="inline-flex items-center gap-[2px] h-3 shrink-0" aria-hidden="true">
            {[0.55, 1, 0.7].map((k, i) => (
              <span
                key={i}
                className="w-[2px] rounded-full bg-sky-400/90 transition-[height] duration-75"
                style={{ height: `${Math.max(3, Math.round(11 * Math.min(1, 0.18 + voice.level * k)))}px` }}
              />
            ))}
          </span>
        )}
        <div className="min-w-0 flex flex-col justify-center">
          {line ? (
            <span className="text-[13px] leading-tight truncate">{line}</span>
          ) : (
            <span className="text-[12.5px] text-zinc-400">{status}</span>
          )}
          {line && status && <span className="text-[10.5px] leading-tight text-zinc-500">{status}</span>}
        </div>
        {voice.phase === "thinking" && <span className="voice-dots text-zinc-400" aria-hidden="true" />}
        {closeButton}
      </div>
    );
  }

  // The card: transcript and answer above, the orb's row along the bottom.
  return (
    <div
      ref={boxRef}
      onMouseEnter={() => {
        setHover(true);
        clearHide();
      }}
      onMouseLeave={() => {
        setHover(false);
        if (!answering && !speaking) scheduleHide(3000);
      }}
      onClick={openConversation}
      style={{ borderBottomLeftRadius: chatCornerRadius }}
      className={`voice-island orb-surface w-[300px] rounded-[20px] text-zinc-100 ${sessionRef.current ? "cursor-pointer" : ""}`}
    >
      <div className="px-3.5 pt-3">
        {voice.phase === "error" ? (
          <div className="text-[13px] leading-snug text-zinc-200">{voice.text}</div>
        ) : (
          <>
            {voice.text && <div className="text-[11.5px] leading-snug text-zinc-400 line-clamp-2">{voice.text}</div>}
            <div className="mt-1.5 text-[13px] leading-relaxed text-zinc-50 line-clamp-6">{shownReply}</div>
          </>
        )}
      </div>
      <div style={{ height: orbRoom, paddingLeft: orbRoom }} className="flex items-center justify-between gap-2 pr-1.5">
        <span className="text-[11px] text-zinc-500 truncate">{voice.phase === "error" ? "再说一次试试" : status}</span>
        {closeButton}
      </div>
    </div>
  );
}
