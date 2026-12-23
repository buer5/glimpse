import { useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import type { InteractionMode } from "../../shared/types";
import { usePanelStore } from "../store";

/** Who takes the next message: the chat, the agent, or a call. Every window shows the same. */
export function useAnswerMode() {
  const { snap, agentEnabled, setAgentEnabled } = usePanelStore();
  const [mode, setMode] = useState<InteractionMode>(snap?.interaction_mode ?? "fast");
  useEffect(() => {
    if (snap?.interaction_mode) setMode(snap.interaction_mode);
  }, [snap?.interaction_mode]);
  useEffect(() => {
    const un = api.onInteractionMode((m) => {
      setMode(m);
      setAgentEnabled(m === "deep");
    });
    return () => {
      void un.then((fn) => fn());
    };
  }, [setAgentEnabled]);
  const pick = (m: InteractionMode) => {
    setMode(m);
    setAgentEnabled(m === "deep");
    if (m === "voice") void api.setVoiceDuplex(true).catch(() => {});
    void api.setInteractionMode(m).catch(() => {});
  };
  return { mode: agentEnabled ? "deep" : mode === "voice" ? "voice" : "fast", pick } as const;
}
