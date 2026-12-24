import { loadSounds, play } from "./sounds";

export type Spot = { x: number; y: number };

/** The outline of the pointer in the cloud, around the middle of the cloud, and its tip. */
const OUTLINE: readonly (readonly [number, number])[] = [
  [-6.39, -9.39], [-8.25, -8.25], [-9.21, -6.3], [-9.16, -4.03], [-8.64, -1.72], [-7.95, 0.55], [-7.29, 2.85],
  [-6.66, 5.16], [-5.92, 7.42], [-4.91, 9.5], [-3.32, 11.02], [-1.23, 11.53], [0.82, 10.85], [2.29, 9.19],
  [3.17, 7.03], [4.18, 5], [5.9, 3.59], [7.97, 2.52], [9.76, 1.12], [10.68, -0.86], [10.46, -3.03],
  [9.15, -4.78], [7.14, -5.89], [4.92, -6.74], [2.67, -7.51], [0.38, -8.18], [-1.88, -8.9], [-4.14, -9.49],
];
const TIP = 8.25;

/** The same outline with its tip at 0, 0. */
export const POINTER_SHAPE = (() => {
  const at = (i: number) => {
    const [x, y] = OUTLINE[(i + OUTLINE.length) % OUTLINE.length];
    return { x: (x + TIP) * 1.08, y: (y + TIP) * 1.08 };
  };
  const between = (i: number) => `${((at(i).x + at(i + 1).x) / 2).toFixed(2)} ${((at(i).y + at(i + 1).y) / 2).toFixed(2)}`;
  return `M ${between(-1)} ${OUTLINE.map((_, i) => `Q ${at(i).x.toFixed(2)} ${at(i).y.toFixed(2)} ${between(i)}`).join(" ")} Z`;
})();

/** How long it waits for more to do before it flies back. */
const REST_MS = 900;

const inOut = (t: number) => (t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2);
const out = (t: number) => 1 - (1 - t) ** 3;
const between = (low: number, n: number, high: number) => Math.min(high, Math.max(low, n));
export const stillness = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Runs `step` from 0 to 1. A page that is not drawn gets no frames, so the end comes by the clock as well. */
function tween(dur: number, step: (t: number) => void): { done: Promise<void>; stop: () => void } {
  let over = false;
  let end = () => {};
  const done = new Promise<void>((resolve) => {
    end = () => {
      over = true;
      resolve();
    };
  });
  const from = performance.now();
  const frame = (now: number) => {
    if (over) return;
    const t = between(0, (now - from) / dur, 1);
    step(t);
    if (t < 1) requestAnimationFrame(frame);
    else end();
  };
  if (dur > 0 && !stillness()) requestAnimationFrame(frame);
  window.setTimeout(
    () => {
      if (over) return;
      step(1);
      end();
    },
    stillness() ? 0 : dur + 60
  );
  return { done, stop: end };
}

/** The pointer that lives in the cloud: it flies out to where something happens, and back once there is nothing more. */
export class Pointer {
  /** The middle of the cloud. */
  home: () => Spot = () => ({ x: 0, y: 0 });
  at: Spot = { x: 0, y: 0 };
  isOut = false;
  private el: HTMLElement | null = null;
  private last: Promise<void> = Promise.resolve();
  private waiting = 0;
  private rest = 0;
  private homeward: (() => void) | null = null;

  constructor(private tell: (out: boolean) => void) {}

  readonly attach = (el: HTMLElement | null) => {
    this.el = el;
  };

  /** Does one thing after the other. */
  run(job: () => Promise<void>) {
    window.clearTimeout(this.rest);
    this.homeward?.();
    this.waiting += 1;
    this.last = this.last.then(job).finally(() => {
      this.waiting -= 1;
      if (this.waiting === 0 && this.isOut) this.rest = window.setTimeout(() => this.goHome(), REST_MS);
    });
  }

  /** Flies back when what it is doing is done. */
  goHome() {
    window.clearTimeout(this.rest);
    this.last = this.last.then(async () => {
      if (!this.isOut || this.waiting > 0) return;
      const from = this.at;
      const to = this.dock();
      const dur = between(180, Math.hypot(to.x - from.x, to.y - from.y) * 0.55, 320);
      let there = false;
      const way = tween(dur, (t) => {
        this.put({ x: from.x + (to.x - from.x) * inOut(t), y: from.y + (to.y - from.y) * inOut(t) });
        there = t === 1;
      });
      // More to do: it turns round in the air.
      this.homeward = way.stop;
      await way.done;
      this.homeward = null;
      if (!there) return;
      this.isOut = false;
      this.show();
      this.tell(false);
      play("return");
    });
  }

  /** Flies there. It is quick, since what it points at is happening. */
  async fly(to: Spot) {
    if (!this.isOut) {
      this.isOut = true;
      this.put(this.dock());
      this.show();
      this.tell(true);
      void loadSounds();
      play("leave");
    }
    const from = this.at;
    const dur = this.waiting > 1 ? 90 : between(110, Math.hypot(to.x - from.x, to.y - from.y) * 0.4, 220);
    await tween(dur, (t) => this.put({ x: from.x + (to.x - from.x) * inOut(t), y: from.y + (to.y - from.y) * inOut(t) })).done;
  }

  /** Pulls something from where it is. */
  async pull(to: Spot, dur: number) {
    const from = this.at;
    this.el?.setAttribute("data-pressed", "true");
    await tween(dur, (t) => this.put({ x: from.x + (to.x - from.x) * inOut(t), y: from.y + (to.y - from.y) * inOut(t) })).done;
    this.el?.removeAttribute("data-pressed");
  }

  /** Follows a line as it is drawn. */
  async trace(line: SVGPathElement, dur: number) {
    const long = line.getTotalLength();
    await tween(dur, (t) => this.put(line.getPointAtLength(long * out(t)))).done;
  }

  private dock(): Spot {
    const { x, y } = this.home();
    return { x: x - TIP, y: y - TIP };
  }

  private put({ x, y }: Spot) {
    this.at = { x, y };
    if (this.el) this.el.style.transform = `translate3d(${x}px, ${y}px, 0)`;
  }

  private show() {
    this.el?.toggleAttribute("data-out", this.isOut);
  }
}
