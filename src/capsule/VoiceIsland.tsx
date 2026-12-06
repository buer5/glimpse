import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../shared/ipc";
import { CloseIcon } from "../shared/icons";
import type { VoiceRewriteEvent } from "../shared/types";
import { speechText, type VoiceUi } from "../shared/useVoice";

/** Lines the chat protocol uses for actions; they are not part of the answer. */
function visibleReply(text: string): string {
  return text
    .replace(/<!--\/?voice-(?:brief|pending|brief-pending)-->/g, "")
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
  align = "left",
  onSize,
}: {
  voice: VoiceUi;
  orbSize: number;
  orbMood?: string;
  align?: "left" | "right";
  onSize: (size: { w: number; h: number } | null) => void;
}) {
  const [reply, setReply] = useState("");
  const [answering, setAnswering] = useState(false);
  const [speaking, setSpeaking] = useState(false);
  const [visible, setVisible] = useState(false);
  const [hover, setHover] = useState(false);
  const [rewriteCard, setRewriteCard] = useState<VoiceRewriteEvent | null>(null);
  const [copiedFlag, setCopiedFlag] = useState(false);
  const hoverRef = useRef(false);
  const speakingRef = useRef(false);
  const answeringRef = useRef(false);
  const sessionRef = useRef<string | null>(null);
  const awaitingRef = useRef(false);
  const replyRef = useRef("");
  const hideTimer = useRef<number | null>(null);
  const boxRef = useRef<HTMLDivElement | null>(null);

  const setHoverState = (next: boolean) => {
    hoverRef.current = next;
    setHover(next);
  };
  const setSpeakingState = (next: boolean) => {
    speakingRef.current = next;
    setSpeaking(next);
  };
  const setAnsweringState = (next: boolean) => {
    answeringRef.current = next;
    setAnswering(next);
  };

  const clearHide = () => {
    if (hideTimer.current) {
      window.clearTimeout(hideTimer.current);
      hideTimer.current = null;
    }
  };
  const hideIsland = () => {
    clearHide();
    setHoverState(false);
    setVisible(false);
    setSpeakingState(false);
    setAnsweringState(false);
    setRewriteCard(null);
    awaitingRef.current = false;
    api.voiceEndVisual().catch(() => {});
  };
  const scheduleHide = (ms = HIDE_AFTER_MS) => {
    clearHide();
    hideTimer.current = window.setTimeout(hideIsland, ms);
  };

  useEffect(() => {
    if ((voice.target !== "assistant" && voice.target !== "rewrite") || voice.phase === "off") return;
    switch (voice.phase) {
      case "listening":
        setSpeakingState(false);
        setRewriteCard(null);
        // Preserve the reply card & quick actions while waiting silently in follow-up window until user speaks.
        if (voice.meta !== "followup" && !awaitingRef.current && !answeringRef.current) {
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
        setAnsweringState(false);
        clearHide();
        setVisible(true);
        break;
      case "final":
        if (voice.deliver !== "orb") {
          hideIsland();
          break;
        }
        sessionRef.current = sessionRef.current ?? voice.sessionId ?? null;
        setAnsweringState(true);
        setVisible(true);
        break;
      case "error":
        awaitingRef.current = false;
        setAnsweringState(false);
        setVisible(true);
        scheduleHide(4500);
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
      setAnsweringState(true);
      if (ev.delta) replyRef.current += ev.delta;
      if (ev.done) {
        setAnsweringState(false);
        if (ev.error) {
          replyRef.current = ev.error;
          if (!hoverRef.current) scheduleHide(3500);
        } else {
          const shown = visibleReply(replyRef.current);
          const willSpeak = Boolean(shown && ev.should_speak !== false);
          if (willSpeak) {
            if (ev.spoken_by_backend) {
              setSpeakingState(true);
            } else {
              setSpeakingState(true);
              api.voiceSpeak(speechText(shown, 68)).catch(() => setSpeakingState(false));
            }
          }
          if (!hoverRef.current) {
            scheduleHide(willSpeak ? HIDE_AFTER_MS + 4000 : HIDE_AFTER_MS);
          }
        }
      }
      setReply(replyRef.current);
    });
    const unRewrite = api.onVoiceRewrite((ev) => {
      awaitingRef.current = false;
      setAnsweringState(false);
      setRewriteCard(ev);
      setVisible(true);
      scheduleHide(10000);
    });
    return () => {
      unBrief.then((fn) => fn());
      unRewrite.then((fn) => fn());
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
          setSpeakingState(false);
          if (!hoverRef.current) scheduleHide();
        })
        .catch(() => setSpeakingState(false));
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
  const keepFollowUpCard = listening && voice.meta === "followup" && !voice.text && Boolean(shownReply);
  const expanded = Boolean(shownReply) || Boolean(rewriteCard) || voice.phase === "error";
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
      ? voice.target === "rewrite"
        ? "松开即改写/直输"
        : "松开就发送"
      : voice.meta === "followup"
        ? "追问窗 · 直接继续说"
        : voice.meta === "duplex"
          ? "自由对讲 · 在听"
          : "在听"
    : voice.phase === "thinking"
      ? voice.meta === "retranscribe"
        ? "正在重译"
        : "正在识别"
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

  // The pill: one row the height of the orb, text to its right (or left when right-anchored).
  const isRight = align === "right";
  const cornerStyle = isRight
    ? { borderBottomRightRadius: chatCornerRadius }
    : { borderBottomLeftRadius: chatCornerRadius };

  if (!expanded || (listening && !keepFollowUpCard)) {
    const line = voice.text;
    return (
      <div
        ref={boxRef}
        data-align={align}
        onMouseEnter={() => {
          setHoverState(true);
          clearHide();
        }}
        onMouseLeave={() => {
          setHoverState(false);
          if (!answeringRef.current && !speakingRef.current && voice.phase !== "listening" && voice.phase !== "thinking") {
            scheduleHide(3500);
          }
        }}
        onClick={listening ? () => api.voiceFinish().catch(() => {}) : undefined}
        title={listening ? "点击结束说话并发送" : undefined}
        style={{
          height: orbRoom,
          paddingLeft: isRight ? 10 : orbRoom,
          paddingRight: isRight ? orbRoom : 6,
          ...cornerStyle,
        }}
        className={`voice-island orb-surface inline-flex items-center gap-2 rounded-full text-zinc-100 max-w-[300px] ${
          isRight ? "flex-row-reverse" : ""
        } ${listening ? "cursor-pointer" : ""}`}
      >
        <div className={`min-w-0 flex flex-col justify-center ${isRight ? "text-right" : ""}`}>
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
      data-align={align}
      onMouseEnter={() => {
        setHoverState(true);
        clearHide();
      }}
      onMouseLeave={() => {
        setHoverState(false);
        if (!answeringRef.current && !speakingRef.current && voice.phase !== "listening" && voice.phase !== "thinking") {
          scheduleHide(3500);
        }
      }}
      onClick={!rewriteCard ? openConversation : undefined}
      style={cornerStyle}
      className={`voice-island orb-surface w-[300px] rounded-[20px] text-zinc-100 ${sessionRef.current && !rewriteCard ? "cursor-pointer" : ""}`}
    >
      <div className="px-3.5 pt-3">
        {rewriteCard ? (
          <div className="space-y-1.5">
            <div className="text-[11px] text-zinc-400 truncate">改写指令：{rewriteCard.instruction}</div>
            <div className="text-[12.5px] leading-relaxed text-zinc-50 line-clamp-5">{rewriteCard.rewritten}</div>
            <div className="pt-1 flex items-center gap-1.5">
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  api.voiceRewriteApply(rewriteCard.rewritten).catch(() => {});
                  hideIsland();
                }}
                className="h-6 px-2.5 rounded-full bg-[#2563eb] hover:bg-[#1d4ed8] text-[11px] text-white cursor-pointer"
              >
                替换回原窗口
              </button>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  navigator.clipboard?.writeText(rewriteCard.rewritten).catch(() => {});
                  setCopiedFlag(true);
                  window.setTimeout(() => setCopiedFlag(false), 1200);
                }}
                className="h-6 px-2 rounded-full bg-white/10 hover:bg-white/20 text-[11px] text-zinc-200 cursor-pointer"
              >
                {copiedFlag ? "已复制" : "复制"}
              </button>
            </div>
          </div>
        ) : voice.phase === "error" ? (
          <div className="space-y-1.5">
            <div className="text-[13px] leading-snug text-zinc-200">{voice.text}</div>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                api.voiceRetranscribe().catch(() => {});
              }}
              className="h-6 px-2.5 rounded-full bg-white/10 hover:bg-white/20 text-[11px] text-zinc-200 cursor-pointer"
            >
              一键重译
            </button>
          </div>
        ) : (
          <>
            {voice.text && <div className="text-[11.5px] leading-snug text-zinc-400 line-clamp-2">{voice.text}</div>}
            <div className="mt-1.5 text-[13px] leading-relaxed text-zinc-50 line-clamp-6">{shownReply}</div>
            {!answering && shownReply && (
              <div className="mt-2 pt-1.5 border-t border-white/10 flex items-center gap-1.5 text-[10.5px]">
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    setSpeakingState(true);
                    api.voiceSpeak(speechText(shownReply, 68)).catch(() => setSpeakingState(false));
                  }}
                  className="h-6 px-2.5 rounded-full bg-white/10 hover:bg-white/20 text-zinc-200 cursor-pointer"
                >
                  重播
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    navigator.clipboard?.writeText(shownReply).catch(() => {});
                    setCopiedFlag(true);
                    window.setTimeout(() => setCopiedFlag(false), 1200);
                  }}
                  className="h-6 px-2.5 rounded-full bg-white/10 hover:bg-white/20 text-zinc-200 cursor-pointer"
                >
                  {copiedFlag ? "已复制" : "复制"}
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    api.voiceStart("assistant").catch(() => {});
                  }}
                  className="h-6 px-2.5 rounded-full bg-white/10 hover:bg-white/20 text-zinc-200 cursor-pointer"
                >
                  追问
                </button>
              </div>
            )}
          </>
        )}
      </div>
      <div
        style={{
          height: orbRoom,
          paddingLeft: isRight ? 8 : orbRoom,
          paddingRight: isRight ? orbRoom : 6,
        }}
        className={`flex items-center justify-between gap-2 ${isRight ? "flex-row-reverse" : ""}`}
      >
        <span className="text-[11px] text-zinc-500 truncate">
          {rewriteCard ? "Alt+D 划词改写" : voice.phase === "error" ? "再说一次或点重译" : status}
        </span>
        {closeButton}
      </div>
    </div>
  );
}
