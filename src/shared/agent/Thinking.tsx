import { useEffect, useState } from "react";
import { AssistantAvatar } from "../AgentCloud";

/** Words that ripple for as long as something goes on. */
export function Ripple({ text }: { text: string }) {
  return (
    <span aria-label={text}>
      {[...text].map((c, i) => (
        <span key={i} aria-hidden="true" className="thinking-char" style={{ animationDelay: `${i * 90}ms` }}>
          {c}
        </span>
      ))}
    </span>
  );
}

/** Before the first word, or when nothing has come for a while. A slow model can take minutes: the seconds show that
 *  the request is still alive. */
export function Thinking({
  says,
  agent = false,
  patient = false,
  beat,
}: {
  says: string;
  /** An agent is at work, not the chat. */
  agent?: boolean;
  /** There are words above already: only a longer silence is worth a note. */
  patient?: boolean;
  /** Changes with every sign of life, and starts the seconds over. */
  beat: unknown;
}) {
  const [secs, setSecs] = useState(0);
  useEffect(() => {
    setSecs(0);
    const since = Date.now();
    const id = window.setInterval(() => setSecs(Math.floor((Date.now() - since) / 1000)), 1000);
    return () => window.clearInterval(id);
  }, [beat]);
  if (patient && secs < 3) return null;
  return (
    <p role="status" className="thinking">
      <span className="thinking-orb">
        <AssistantAvatar size={22} agent={agent ? "run" : null} looking />
      </span>
      <span>
        <Ripple text={says} />
        {secs >= 5 && <span className="font-mono-num"> · {secs} 秒</span>}
      </span>
    </p>
  );
}
