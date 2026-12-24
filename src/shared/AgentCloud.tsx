import { useEffect, useState, type ReactNode } from "react";

/**
 * The assistant's body. Normally the blue orb with two eyes; while Agents mode is on it
 * morphs into a round five-lobed cloud with a >_ face, in the brand blue with the orb's
 * own hairline border. Shared by the corner orb and every avatar in the panel so they all change alike.
 *
 * The SVG body is drawn as five arcs in both shapes (ORB_CIRCLE_PATH / ORB_CLOUD_PATH in
 * global.css), which lets CSS interpolate its `d` property between them.
 */
export type AgentCloudState = "idle" | "run" | "wait";

/** Must match the `d` transition on .orb-morph-body in global.css. */
const AGENT_MORPH_MS = 460;
/** Must match the agent-cloud-spin animation in global.css. */
const CLOUD_SPIN_MS = 1300;

/** Faces the idle cloud flicks to between its usual >_ (drawn in a 34×34 box, white). */
const FACES = ["happy", "squint", "wide", "sleepy", "wink", "smile", "code", "ask", "heart", "dots"] as const;
export type CloudFace = "prompt" | (typeof FACES)[number];

const LINE = {
  fill: "none",
  stroke: "#fff",
  strokeWidth: 2.4,
  strokeLinecap: "round",
  strokeLinejoin: "round",
} as const;

/** The cloud's face: >_ by default, or one of the idle expressions. */
export function PromptFace({ face = "prompt" }: { face?: CloudFace }) {
  switch (face) {
    case "prompt":
      return (
        <g>
          <polyline points="11.5,13 16,17 11.5,21" {...LINE} />
          <rect className="agent-cloud-cursor" x={18} y={19.6} width={6.5} height={2.4} rx={1.2} fill="#fff" />
        </g>
      );
    case "happy":
      return (
        <g className="orb-face-pop" {...LINE}>
          <polyline points="10.5,18.5 13,15.5 15.5,18.5" />
          <polyline points="18.5,18.5 21,15.5 23.5,18.5" />
        </g>
      );
    case "squint":
      return (
        <g className="orb-face-pop" {...LINE}>
          <polyline points="10.5,14.5 14,17 10.5,19.5" />
          <polyline points="23.5,14.5 20,17 23.5,19.5" />
        </g>
      );
    case "wide":
      return (
        <g className="orb-face-pop" {...LINE} strokeWidth={2.2}>
          <circle cx={12.5} cy={17} r={2.4} />
          <circle cx={21.5} cy={17} r={2.4} />
        </g>
      );
    case "sleepy":
      return (
        <g className="orb-face-pop" {...LINE}>
          <line x1={10} y1={17.5} x2={15} y2={17.5} />
          <line x1={19} y1={17.5} x2={24} y2={17.5} />
        </g>
      );
    case "wink":
      return (
        <g className="orb-face-pop" {...LINE}>
          <polyline points="10.5,18.5 13,15.5 15.5,18.5" />
          <line x1={19} y1={17.5} x2={24} y2={17.5} />
        </g>
      );
    case "smile":
      return (
        <g className="orb-face-pop">
          <circle cx={12.5} cy={15} r={1.7} fill="#fff" />
          <circle cx={21.5} cy={15} r={1.7} fill="#fff" />
          <path d="M12.5 19.5 Q17 23.2 21.5 19.5" {...LINE} />
        </g>
      );
    case "code":
      return (
        <g className="orb-face-pop" {...LINE} strokeWidth={2.2}>
          <polyline points="11.5,13.5 8.5,17 11.5,20.5" />
          <line x1={18.6} y1={12.5} x2={15.4} y2={21.5} />
          <polyline points="22.5,13.5 25.5,17 22.5,20.5" />
        </g>
      );
    case "ask":
      return (
        <g className="orb-face-pop">
          <path d="M14.2 13.6 Q14.2 10.8 17 10.8 Q19.8 10.8 19.8 13.4 Q19.8 15.3 17 16.4 L17 18.2" {...LINE} />
          <circle cx={17} cy={22} r={1.4} fill="#fff" />
        </g>
      );
    case "heart":
      return (
        <g className="orb-face-pop">
          <path
            d="M17 22 C11 18 11.6 12.6 14.6 12.6 C16 12.6 17 14 17 14 C17 14 18 12.6 19.4 12.6 C22.4 12.6 23 18 17 22 Z"
            fill="#fff"
          />
        </g>
      );
    case "dots":
      return (
        <g className="orb-face-pop">
          <circle cx={11.5} cy={17} r={1.7} fill="#fff" />
          <circle cx={17} cy={17} r={1.7} fill="#fff" />
          <circle cx={22.5} cy={17} r={1.7} fill="#fff" />
        </g>
      );
  }
}

/**
 * Idle life while Agents mode is on: every 2–4 s the face flicks to a random expression for a
 * moment, and now and then the cloud spins twice instead. Each cloud runs its own clock, so
 * the corner orb and the panel avatars are not in lockstep. Working or waiting keeps >_.
 */
function useCloudIdleLife(active: boolean) {
  const [face, setFace] = useState<CloudFace>("prompt");
  const [spin, setSpin] = useState(false);
  useEffect(() => {
    setFace("prompt");
    setSpin(false);
    if (!active || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const timers: number[] = [];
    const later = (fn: () => void, ms: number) => timers.push(window.setTimeout(fn, ms));
    const next = () =>
      later(() => {
        if (Math.random() < 0.22) {
          setSpin(true);
          later(() => setSpin(false), CLOUD_SPIN_MS);
        } else {
          setFace(FACES[Math.floor(Math.random() * FACES.length)]);
          later(() => setFace("prompt"), 650 + Math.random() * 500);
        }
        next();
      }, 2000 + Math.random() * 2000);
    next();
    return () => timers.forEach((t) => window.clearTimeout(t));
  }, [active]);
  return { face, spin };
}

export function MorphOrb({
  agent,
  mood = "idle",
  dragOver = false,
  eyesClosed = false,
  eyesLook = false,
  voiceWave = false,
  before,
  after,
}: {
  /** null = plain orb; otherwise the cloud in that working state. */
  agent: AgentCloudState | null;
  mood?: string;
  dragOver?: boolean;
  eyesClosed?: boolean;
  eyesLook?: boolean;
  voiceWave?: boolean;
  before?: ReactNode;
  after?: ReactNode;
}) {
  // "leaving" keeps the cloud layer up while it morphs back into the circle, then hands the
  // body back to the plain orb.
  const [phase, setPhase] = useState<"off" | "on" | "leaving">(agent ? "on" : "off");
  const on = agent !== null;
  useEffect(() => {
    if (on) {
      setPhase("on");
      return;
    }
    setPhase((p) => (p === "on" ? "leaving" : p));
    const t = window.setTimeout(() => setPhase("off"), AGENT_MORPH_MS);
    return () => window.clearTimeout(t);
  }, [on]);

  const { face, spin } = useCloudIdleLife(agent === "idle" && !voiceWave);

  return (
    <span className="orb" data-mood={voiceWave ? "listen" : mood} data-drag={dragOver} data-agent={phase}>
      {voiceWave && (
        <>
          <span className="orb-voice-ripple" aria-hidden="true" />
          <span className="orb-voice-ripple delay" aria-hidden="true" />
        </>
      )}
      <svg className="orb-morph" data-state={agent ?? "idle"} data-spin={spin} viewBox="0 0 34 34" aria-hidden="true">
        <path className="orb-morph-body" />
        {!voiceWave && (
          <g className="orb-prompt">
            <PromptFace key={face} face={face} />
          </g>
        )}
      </svg>
      {before}
      {voiceWave ? (
        <span className="orb-voice-bars" aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
      ) : (
        <span className={`orb-eyes ${eyesLook ? "orb-eyes-look" : ""}`} data-closed={eyesClosed}>
          <span className="orb-eye" />
          <span className="orb-eye" />
        </span>
      )}
      {after}
    </span>
  );
}

/** Panel avatar: the same morphing body scaled down, without the floating shadow. */
export function AssistantAvatar({ size, agent, looking }: { size: number; agent: AgentCloudState | null; looking?: boolean }) {
  return (
    <span className="orb-avatar" style={{ zoom: size / 34 }}>
      <MorphOrb agent={agent} eyesLook={looking} />
    </span>
  );
}
