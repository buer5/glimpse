// The cut: 9:16, 120 BPM (1 beat = 0.5 s = 30 frames). Scenes keep their storyboard (source) windows;
// `cut` plays source windows back to back, and every length is a whole number of beats.
import S01 from './scenes/S01.js';
import S02 from './scenes/S02.js';
import S03 from './scenes/S03.js';
import S05 from './scenes/S05.js';
import S06 from './scenes/S06.js';
import S07 from './scenes/S07.js';
import S11 from './scenes/S11.js';
import S13 from './scenes/S13.js';
import S14 from './scenes/S14.js';
import S15 from './scenes/S15.js';
import S16 from './scenes/S16.js';
import S17 from './scenes/S17.js';
import S18 from './scenes/S18.js';
import S20 from './scenes/S20.js';
import S21 from './scenes/S21.js';
import S22 from './scenes/S22.js';
import S23 from './scenes/S23.js';
import S24 from './scenes/S24.js';
import S28 from './scenes/S28.js';
import S29 from './scenes/S29.js';
import S30 from './scenes/S30.js';
import { hud } from './lib/hud.js';
import { fx } from './lib/fx.js';

export const timeline = {
  bpm: 120,
  duration: 72,
  scenes: [
    { id: 'S01', start: 0, end: 3, mod: S01 }, // 03:00 cold open
    { id: 'S02', start: 3, end: 5, mod: S02 }, // rewind to 08:00
    { id: 'S03', start: 5, end: 6.5, mod: S03 }, // the corner seat
    { id: 'S05', start: 8.5, end: 11, mod: S05 }, // you stop, it glances
    { id: 'S06', start: 11, end: 14, mod: S06 }, // 7 glances, 1 word
    { id: 'S07', start: 14, end: 16, mod: S07 }, // screen share: it steps out
    { id: 'S11', start: 22, end: 26, mod: S11 }, // password: eyes shut
    { id: 'S13', start: 27.5, end: 29, mod: S13 }, // timeout #12
    { id: 'S14', start: 29, end: 31.5, mod: S14 }, // you say it
    { id: 'S15', start: 31.5, end: 32, mod: S15 }, // silent beat
    { id: 'S16', start: 32, end: 34, mod: S16 }, // THE DROP: 03:00, >_
    { id: 'S17', start: 34, end: 37, mod: S17 }, // reads the logs
    { id: 'S18', start: 37, end: 40, mod: S18 }, // fixes the config
    { id: 'S20', start: 42, end: 44, mod: S20 }, // red/green diff, undo
    { id: 'S21', start: 44, end: 46, mod: S21 }, // five permission modes
    { id: 'S24', start: 46, end: 47.5, mod: S24 }, // memory
    { id: 'S22', start: 47.5, end: 49.5, mod: S22 }, // 30+ slash commands
    { id: 'S23', start: 49.5, end: 52, mod: S23 }, // reminder at 09:30
    { id: 'S28', start: 60, end: 64, mod: S28 }, // final hit
    { id: 'S29', start: 64, end: 66.5, mod: S29 }, // end card
    { id: 'S30', start: 68, end: 71, mod: S30 }, // count the blinks
    { id: 'hud', start: 0, end: 72, z: 900, mod: hud },
    { id: 'fx', start: 0, end: 72, z: 1000, mod: fx({ grain: 0.035, vignette: 0, boost: [[2, 2.5], [32, 32.5], [60, 60.5]], off: [[31.5, 32]] }) },
  ],
  // 47.5 s: source windows played back to back.
  cut: [
    [0, 3], [3, 5], [5, 6.5], [8.5, 11], [11, 13.5], [14, 16], [22.5, 26], [27.5, 29], [29, 31.5], [31.5, 32],
    [32, 34], [34, 36.5], [37, 39.5], [42, 52], [60, 63.5], [64, 66.5], [68, 71],
  ],
  // Sub-frame motion blur windows in source time (render.mjs averages sub-frames here).
  blur: [[5.5, 6.0], [9.75, 10.0], [32.0, 32.5], [34.0, 34.5], [50.3, 50.55], [60.0, 60.5]],
};
