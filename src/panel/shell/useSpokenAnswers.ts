import { useEffect, useRef } from "react";
import { displayText } from "../../shared/agent/protocol";
import { api } from "../../shared/ipc";
import { speechText, useVoice } from "../../shared/useVoice";
import { usePanelStore } from "../store";

const LISTEN_AGAIN_MS = 300;
const NO_REPLY_MS = 2500;

/** Hands the word back once the answer has been read out. */
function listenAfterwards() {
  const id = window.setInterval(() => {
    api
      .voiceIsSpeaking()
      .then((speaking) => {
        if (speaking) return;
        window.clearInterval(id);
        void api.voiceContinueDuplex().catch(() => {});
      })
      .catch(() => window.clearInterval(id));
  }, LISTEN_AGAIN_MS);
}

/** A question spoken while the window is open goes into the conversation in it, whatever page shows, and its answer is
 *  read out. In a live conversation it is your turn again after that. */
export function useSpokenAnswers(inCall: boolean) {
  const { messages, streaming, streamError, sendMessage, setTab, setTodayOpen } = usePanelStore();
  const voice = useVoice();
  const asked = useRef<"no" | "sent" | "answering">("no");

  useEffect(() => {
    if (voice.phase !== "final" || voice.target !== "assistant" || voice.deliver !== "panel" || !voice.text) return;
    setTodayOpen(false);
    setTab("chat");
    asked.current = "sent";
    void sendMessage(voice.text, undefined, true);
    // Each spoken question is asked once, whatever else changed meanwhile.
  }, [voice.seq]);

  useEffect(() => {
    if (streamError) {
      asked.current = "no";
      return;
    }
    if (asked.current === "sent") {
      if (streaming) {
        asked.current = "answering";
        return;
      }
      const id = window.setTimeout(() => {
        if (asked.current === "sent") asked.current = "no";
      }, NO_REPLY_MS);
      return () => window.clearTimeout(id);
    }
    if (asked.current !== "answering" || streaming) return;
    asked.current = "no";
    const answer = [...messages].reverse().find((m) => m.role === "assistant" && displayText(m.content));
    if (answer) {
      api
        .voiceSpeak(speechText(displayText(answer.content)))
        .then(() => inCall && listenAfterwards())
        .catch(() => {});
    } else if (inCall) void api.voiceContinueDuplex().catch(() => {});
  }, [streaming, messages, streamError]);
}
