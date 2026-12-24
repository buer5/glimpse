import { api } from "../shared/ipc";

export type Sound = "connect" | "disconnect" | "leave" | "return" | "click" | "key";

let on = false;
let audio: AudioContext | null = null;

/** Reads whether the user wants them. */
export const loadSounds = () =>
  api
    .getUseApiConfig()
    .then((c) => {
      on = c.sounds;
    })
    .catch(() => {});

/** A soft muffled tone, gliding from one pitch to the other. */
function tone(ctx: AudioContext, from: number, to: number, after: number, dur: number, loud: number, dull: number) {
  const t = ctx.currentTime + after;
  const osc = ctx.createOscillator();
  const low = ctx.createBiquadFilter();
  const gain = ctx.createGain();
  osc.frequency.setValueAtTime(from, t);
  osc.frequency.exponentialRampToValueAtTime(to, t + dur * 0.72);
  low.type = "lowpass";
  low.frequency.value = dull;
  gain.gain.setValueAtTime(0.0001, t);
  gain.gain.linearRampToValueAtTime(loud, t + Math.min(0.014, dur * 0.2));
  gain.gain.exponentialRampToValueAtTime(0.0001, t + dur);
  osc.connect(low).connect(gain).connect(ctx.destination);
  osc.start(t);
  osc.stop(t + dur + 0.02);
}

/** The short noise of something pressed. */
function tap(ctx: AudioContext, pitch: number, q: number, dur: number, loud: number) {
  const len = Math.max(1, Math.floor(ctx.sampleRate * dur));
  const buffer = ctx.createBuffer(1, len, ctx.sampleRate);
  const data = buffer.getChannelData(0);
  for (let i = 0; i < len; i++) data[i] = (Math.random() * 2 - 1) * Math.exp(-i / (len * 0.24));
  const source = ctx.createBufferSource();
  source.buffer = buffer;
  const band = ctx.createBiquadFilter();
  band.type = "bandpass";
  band.frequency.value = pitch;
  band.Q.value = q;
  const gain = ctx.createGain();
  gain.gain.value = loud;
  source.connect(band).connect(gain).connect(ctx.destination);
  source.start();
}

export function play(sound: Sound) {
  if (!on) return;
  audio ??= new AudioContext();
  void audio.resume();
  switch (sound) {
    case "connect":
      tone(audio, 329.63, 329.63, 0, 0.11, 0.055, 1050);
      tone(audio, 493.88, 493.88, 0.07, 0.16, 0.062, 1180);
      break;
    case "disconnect":
      tone(audio, 493.88, 493.88, 0, 0.09, 0.042, 950);
      tone(audio, 329.63, 329.63, 0.06, 0.14, 0.038, 880);
      break;
    case "leave":
      tone(audio, 220, 325, 0, 0.075, 0.028, 780);
      break;
    case "return":
      tone(audio, 255, 155, 0, 0.07, 0.028, 620);
      break;
    case "click":
      tap(audio, 1450, 1.5, 0.018, 0.042);
      tone(audio, 125, 76, 0, 0.028, 0.032, 340);
      break;
    case "key":
      tap(audio, 2150 + (Math.random() - 0.5) * 240, 1.9, 0.014, 0.028);
      tone(audio, 235, 130, 0, 0.02, 0.016, 620);
      break;
  }
}
