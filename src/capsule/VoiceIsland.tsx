import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Ripple } from "../shared/agent/Thinking";
import { api } from "../shared/ipc";
import { CloseIcon } from "../shared/icons";
import type { VoiceRewriteEvent } from "../shared/types";
import { IconButton } from "../shared/ui";
import { useCopyFeedback } from "../shared/useCopyFeedback";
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
  const [copiedFlag, markCopied] = useCopyFeedback();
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
    // Its size at rest: it is still small when it starts to grow out of the orb.
    const report = () => onSize({ w: el.offsetWidth, h: el.offsetHeight });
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
  const chatCornerRadius = orbMood === "chat" ? "calc(11px * var(--smooth))" : undefined;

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
        ? "松开就改写"
        : "松开就发送"
      : voice.meta === "followup"
        ? "直接接着说"
        : voice.meta === "duplex"
          ? "在听"
          : "在听"
    : voice.phase === "thinking"
      ? voice.meta === "retranscribe"
        ? "正在重新识别"
        : "正在识别"
      : answering && !shownReply
        ? "正在想"
        : speaking
          ? "正在朗读"
          : shownReply
            ? "点开看完整对话"
            : null;

  const closeButton = (
    <span className="shrink-0" onClick={(e) => e.stopPropagation()}>
      <IconButton label="关闭" onClick={dismiss}>
        <CloseIcon />
      </IconButton>
    </span>
  );

  // The pill: one row the height of the orb, text to its right (or left when right-anchored).
  const isRight = align === "right";
  const cornerStyle = isRight
    ? { borderBottomRightRadius: chatCornerRadius }
    : { borderBottomLeftRadius: chatCornerRadius };

  if (!expanded || (listening && !keepFollowUpCard)) {
    const line = voice.text;
    const busy = voice.phase === "thinking" || answering;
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
        className={`voice-island float-surface float-round inline-flex items-center gap-2 rounded-full max-w-[300px] ${
          isRight ? "flex-row-reverse" : ""
        } ${listening ? "cursor-pointer" : ""}`}
      >
        <div className={`min-w-0 flex flex-col justify-center ${isRight ? "text-right" : ""}`}>
          {line ? (
            <span className="text-ui leading-tight truncate">{line}</span>
          ) : (
            <span className="text-ui text-[var(--text-muted)] whitespace-nowrap">{busy ? <Ripple text={status ?? ""} /> : status}</span>
          )}
          {line && status && <span className="text-caption leading-tight text-[var(--text-muted)]">{status}</span>}
        </div>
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
      className={`voice-island float-surface w-[300px] rounded-[calc(23px*var(--smooth))] ${sessionRef.current && !rewriteCard ? "cursor-pointer" : ""}`}
    >
      <div className="px-4 pt-3.5">
        {rewriteCard ? (
          <div className="space-y-1.5">
            <div className="text-caption text-[var(--text-muted)] truncate">{rewriteCard.instruction}</div>
            <div className="text-body leading-relaxed line-clamp-5">{rewriteCard.rewritten}</div>
            <div className="-mr-2 pt-1 flex items-center justify-end gap-1">
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  api.voiceRewriteApply(rewriteCard.rewritten).catch(() => {});
                  hideIsland();
                }}
                data-tone="primary"
                className="ui-pill order-last"
              >
                替换回原窗口
              </button>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  navigator.clipboard?.writeText(rewriteCard.rewritten).catch(() => {});
                  markCopied(true);
                }}
                className="ui-pill"
              >
                {copiedFlag ? "已复制" : "复制"}
              </button>
            </div>
          </div>
        ) : voice.phase === "error" ? (
          <div className="space-y-1.5">
            <div className="text-body leading-snug">{voice.text}</div>
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                api.voiceRetranscribe().catch(() => {});
              }}
              className="ui-pill -ml-1"
            >
              重新识别
            </button>
          </div>
        ) : (
          <>
            {voice.text && <div className="text-caption leading-snug text-[var(--text-muted)] line-clamp-2">{voice.text}</div>}
            <div className="mt-1.5 text-body leading-relaxed line-clamp-6">{shownReply}</div>
            {!answering && shownReply && (
              <div className="-ml-1 mt-2 flex items-center gap-1">
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    setSpeakingState(true);
                    api.voiceSpeak(speechText(shownReply, 68)).catch(() => setSpeakingState(false));
                  }}
                  className="ui-pill"
                >
                  再读一遍
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    navigator.clipboard?.writeText(shownReply).catch(() => {});
                    markCopied(true);
                  }}
                  className="ui-pill"
                >
                  {copiedFlag ? "已复制" : "复制"}
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    api.voiceStart("assistant").catch(() => {});
                  }}
                  className="ui-pill"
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
        <span className="text-caption text-[var(--text-muted)] truncate">
          {rewriteCard ? "改写好了" : voice.phase === "error" ? "也可以再说一次" : status}
        </span>
        {closeButton}
      </div>
    </div>
  );
}
