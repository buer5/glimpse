import { createContext, useContext, useEffect, useRef } from "react";
import type { VoiceDuplexEvent } from "../../shared/types";

/** The small window as its parts see it. */
export interface Frame {
  /** Puts the window away. */
  close: () => void;
  /** Goes on in the big window, with the conversation that is open here. */
  expand: () => void;
  /** The live voice conversation. */
  call: VoiceDuplexEvent;
}

const FrameContext = createContext<Frame | null>(null);

export const FrameProvider = FrameContext.Provider;

export function useFrame(): Frame {
  const frame = useContext(FrameContext);
  if (!frame) throw new Error("useFrame needs a FrameProvider");
  return frame;
}

/** What lies over the open page, the innermost last. */
const layers: { current: () => void }[] = [];

/** While this is shown, Escape calls `close` and leaves what lies under it alone. */
export function useLayer(close: () => void) {
  const latest = useRef(close);
  latest.current = close;
  useEffect(() => {
    layers.push(latest);
    return () => void layers.splice(layers.indexOf(latest), 1);
  }, []);
}

/** Closes the innermost layer, if there is one. */
export function closeLayer(): boolean {
  const top = layers.at(-1);
  top?.current();
  return top !== undefined;
}
