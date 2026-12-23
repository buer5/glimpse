import { useCallback, useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import { isTauriRuntime } from "../../shared/lifePreview";
import type { VoiceDuplexEvent } from "../../shared/types";
import { getV180State, patchV180State, subscribeV180State } from "../../shared/v180Preview";

/** The live voice conversation and the live transcript, and what turns them on and off. The preview in a browser has a
 *  state of its own for both. */
export function useVoiceTools() {
  const live = isTauriRuntime();
  const [demo, setDemo] = useState(getV180State);
  const [call, setCall] = useState<VoiceDuplexEvent>({ active: false, phase: "idle", turns: 0 });
  const [transcript, setTranscript] = useState(false);
  useEffect(() => subscribeV180State(() => setDemo(getV180State())), []);
  useEffect(() => {
    const un = [api.onVoiceDuplex(setCall), api.onOpenTranscript(() => setTranscript(true))];
    return () => un.forEach((p) => void p.then((fn) => fn()));
  }, []);

  const active = live ? call.active : demo.duplexActive;
  /** Without `on`, it changes to the other. */
  const setTalking = useCallback(
    (on?: boolean) => {
      const next = on ?? !active;
      if (live) void api.setVoiceDuplex(next).catch(() => {});
      else patchV180State({ duplexActive: next, duplexPhase: "listening" });
    },
    [live, active]
  );
  const showTranscript = useCallback(
    (open: boolean) => {
      if (live) setTranscript(open);
      else patchV180State({ transcriptOpen: open });
    },
    [live]
  );
  return {
    call: live ? call : { active, phase: demo.duplexPhase, turns: demo.duplexTurns },
    setTalking,
    transcript: live ? transcript : demo.transcriptOpen,
    showTranscript,
  };
}
