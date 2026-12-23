import { useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import { isTauriRuntime } from "../../shared/lifePreview";
import type { LiveTranscriptLine } from "../../shared/types";
import { LIVE_TRANSCRIPT_SCRIPT } from "../../shared/v180Preview";

export type SoundSource = "both" | "system" | "mic";

/** What is said in the preview, which hears nothing. */
const SCRIPT: LiveTranscriptLine[] = LIVE_TRANSCRIPT_SCRIPT.map((l, i) => ({
  ...l,
  id: `demo-${i}`,
  action_item: l.text.startsWith("待办：") ? l.text.slice(3) : null,
}));
const SCRIPT_START = { lines: 4, secs: 42 };
const SCRIPT_GAP_MS = 2200;

const flip = (list: string[], id: string) => (list.includes(id) ? list.filter((x) => x !== id) : [...list, id]);

/** What is being said, written down for as long as `open`. The window is drawn anew each time it opens, so this is kept
 *  outside of it: what was heard stays until it is used or cleared. */
export function useTranscript(open: boolean) {
  const live = isTauriRuntime();
  const [lines, setLines] = useState(live ? [] : SCRIPT.slice(0, SCRIPT_START.lines));
  const [secs, setSecs] = useState(live ? 0 : SCRIPT_START.secs);
  /** Goes up when it starts from the beginning. */
  const [take, setTake] = useState(0);
  const [paused, setPaused] = useState(false);
  const [source, setSource] = useState<SoundSource>("both");
  /** What it listens to, or why it cannot. */
  const [status, setStatus] = useState<{ text: string; failed: boolean } | null>(null);
  const [names, setNames] = useState<Record<string, string>>({});
  const [marked, setMarked] = useState<string[]>([]);
  /** Lines whose to-do is in the notes already. */
  const [noted, setNoted] = useState<string[]>([]);
  const hearing = open && !paused;

  useEffect(() => {
    if (open) setPaused(false);
  }, [open]);

  useEffect(() => {
    if (!live) return;
    const un = api.onLiveTranscript((line) => setLines((cur) => [...cur, line]));
    return () => void un.then((fn) => fn());
  }, [live]);

  useEffect(() => {
    if (!live || !hearing) return;
    let left = false;
    api
      .startLiveTranscript(source)
      .then((text) => !left && setStatus({ text, failed: false }))
      .catch((e) => {
        if (left) return;
        setStatus({ text: String(e), failed: true });
        setPaused(true);
      });
    return () => {
      left = true;
      void api.stopLiveTranscript().catch(() => {});
    };
  }, [live, hearing, source]);

  // By the clock: a hidden window's timers run late.
  useEffect(() => {
    if (!hearing) return;
    const from = Date.now() - secs * 1000;
    const timer = window.setInterval(() => setSecs(Math.round((Date.now() - from) / 1000)), 1000);
    return () => window.clearInterval(timer);
  }, [hearing, take]);

  useEffect(() => {
    if (live || !hearing || lines.length >= SCRIPT.length) return;
    const timer = window.setTimeout(() => setLines(SCRIPT.slice(0, lines.length + 1)), SCRIPT_GAP_MS);
    return () => window.clearTimeout(timer);
  }, [live, hearing, lines.length]);

  return {
    lines,
    secs,
    paused,
    status,
    source,
    listenTo: setSource,
    togglePaused: () => setPaused((p) => !p),
    marked,
    mark: (id: string) => setMarked((cur) => flip(cur, id)),
    noted,
    setNoted,
    nameOf: (speaker: string) => names[speaker] ?? speaker,
    rename: (speaker: string, name: string) => setNames((cur) => ({ ...cur, [speaker]: name })),
    clear: () => {
      setLines([]);
      setSecs(0);
      setNames({});
      setMarked([]);
      setNoted([]);
      setTake((n) => n + 1);
    },
  };
}

export type Transcript = ReturnType<typeof useTranscript>;
