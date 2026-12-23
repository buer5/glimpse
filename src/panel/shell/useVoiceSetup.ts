import { useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import type { VoiceConfigPayload } from "../../shared/types";

const SINGLE_KEYS: Record<string, string> = { RightAlt: "右 Alt", Mouse4: "鼠标侧键" };

const named = (keys: string | undefined) => (keys ? (SINGLE_KEYS[keys] ?? keys.replace(/\+/g, " ")) : undefined);

/** The words that wake Glimpse, while it listens for them, and the voice shortcuts as they are set now. */
export function useVoiceSetup() {
  const [config, setConfig] = useState<VoiceConfigPayload | null>(null);
  const [listening, setListening] = useState(false);
  useEffect(() => {
    const load = () =>
      api
        .getVoiceStatus()
        .then((status) => {
          setConfig(status.config);
          setListening(status.config.wake_enabled && status.kws_running);
        })
        .catch(() => {});
    void load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, []);
  const word = config?.wake_phrases.split(/[,，;；、\n]/).map((s) => s.trim()).find(Boolean);
  return {
    wakeWord: listening && word ? word : null,
    talk: config?.ptt_enabled ? named(config.ptt_hotkey) : undefined,
    call: named(config?.hotkey_duplex),
    transcript: named(config?.hotkey_transcript),
  };
}
