import { useEffect, useState } from "react";
import { api } from "./ipc";
import type { VoiceEvent } from "./types";

export interface VoiceUi {
  /** `off` until the first event, and after a request ends without text. */
  phase: VoiceEvent["phase"] | "off";
  target: VoiceEvent["target"];
  text: string;
  level: number;
  hold: boolean;
  deliver?: VoiceEvent["deliver"];
  sessionId?: string;
  meta?: string;
  /** Bumped per event, so effects can react to a repeated final with the same text. */
  seq: number;
}

const OFF: VoiceUi = { phase: "off", target: "assistant", text: "", level: 0, hold: false, seq: 0 };

function reduce(prev: VoiceUi, ev: VoiceEvent): VoiceUi {
  const seq = prev.seq + 1;
  switch (ev.phase) {
    case "listening": {
      // A new request starts from an empty transcript; level-only updates keep the text.
      const fresh = prev.phase !== "listening" || prev.target !== ev.target;
      return {
        ...prev,
        phase: "listening",
        target: ev.target,
        text: ev.text || (fresh ? "" : prev.text),
        level: ev.text ? prev.level : ev.level,
        hold: ev.text ? prev.hold : ev.hold,
        deliver: undefined,
        sessionId: undefined,
        meta: ev.meta ?? prev.meta,
        seq,
      };
    }
    case "thinking":
      return { ...prev, phase: "thinking", target: ev.target, level: 0, hold: false, meta: ev.meta, seq };
    case "final":
      return { ...prev, phase: "final", target: ev.target, text: ev.text, deliver: ev.deliver, sessionId: ev.session_id, level: 0, hold: false, meta: ev.meta, seq };
    case "error":
      return { ...prev, phase: "error", target: ev.target, text: ev.text, level: 0, hold: false, meta: ev.meta, seq };
    default:
      return { ...OFF, seq };
  }
}

/** The current voice request, following `glimpse://voice`. */
export function useVoice(): VoiceUi {
  const [state, setState] = useState<VoiceUi>(OFF);
  useEffect(() => {
    const un = api.onVoice((ev) => setState((prev) => reduce(prev, ev)));
    return () => {
      un.then((fn) => fn());
    };
  }, []);
  return state;
}

/** A reply as it should sound: no markdown, code or links, and only one concise sentence. */
export function speechText(markdown: string, max = 68): string {
  const plain = markdown
    .replace(/<!--voice-brief-->[\s\S]*?<!--\/voice-brief-->/g, " ")
    .replace(/<!--voice-brief-pending-->/g, " ")
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/`([^`]*)`/g, "$1")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/https?:\/\/\S+/g, " ")
    .replace(/^\s*(#{1,6}|>|[-*+]|\d+\.)\s+/gm, "")
    .replace(/[*_~|]/g, "")
    .replace(/\s+/g, " ")
    .trim();
  if (!plain) return "";
  const firstEnd = plain.search(/[。！？]|(?<![\dA-Za-z])\.\s/);
  if (firstEnd >= 8 && firstEnd <= max) {
    return plain.slice(0, firstEnd + 1).trim();
  }
  if (plain.length <= max) return plain;
  const cut = plain.slice(0, max);
  const end = Math.max(cut.lastIndexOf("。"), cut.lastIndexOf("！"), cut.lastIndexOf("？"), cut.lastIndexOf("，"), cut.lastIndexOf(". "));
  return end >= 12 ? cut.slice(0, end + 1) : `${cut}…`;
}
