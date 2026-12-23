import { useEffect, useRef, useState } from "react";
import { api } from "../../shared/ipc";
import { useVoice } from "../../shared/useVoice";

const ERROR_MS = 4000;

const begin = () => void api.voiceStart("dictation").catch(() => {});

/** Speech in the composer: words spoken into the draft, and how a spoken question is coming along. */
export function useDictation({ draft, setDraft, focus }: { draft: string; setDraft: (text: string) => void; focus: () => void }) {
  const voice = useVoice();
  /** What stood in the box before the words came. */
  const before = useRef("");
  /** The error that has been read. */
  const [read, setRead] = useState(0);
  const active = voice.phase === "listening" || voice.phase === "thinking";
  const dictating = active && voice.target === "dictation";

  useEffect(() => {
    if (voice.phase !== "error") return;
    const { seq } = voice;
    const id = window.setTimeout(() => setRead(seq), ERROR_MS);
    return () => window.clearTimeout(id);
  }, [voice.phase, voice.seq]);

  useEffect(() => {
    if (voice.target !== "dictation" || !voice.text) return;
    if (voice.phase !== "listening" && voice.phase !== "final") return;
    setDraft(before.current ? `${before.current} ${voice.text}` : voice.text);
    if (voice.phase === "final") focus();
    // Each event of the voice counts once, whatever else changed meanwhile.
  }, [voice.seq]);

  const finish = () => void api.voiceFinish().catch(() => {});
  const cancel = () => {
    void api.voiceCancel().catch(() => {});
    if (voice.target === "dictation") setDraft(before.current);
  };
  const toggle = () => {
    if (dictating) {
      finish();
      return;
    }
    before.current = draft.trim();
    begin();
  };

  useEffect(() => {
    const start = () => {
      before.current = "";
      begin();
    };
    window.addEventListener("glimpse:start-dictation", start);
    return () => window.removeEventListener("glimpse:start-dictation", start);
  }, []);

  // Escape drops what is being said before it does anything else.
  const drop = useRef(cancel);
  drop.current = cancel;
  useEffect(() => {
    if (!active) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      drop.current();
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [active]);

  return {
    voice,
    active,
    dictating,
    error: voice.phase === "error" && read !== voice.seq ? voice.text : null,
    dismiss: () => setRead(voice.seq),
    toggle,
    finish,
    cancel,
  };
}
