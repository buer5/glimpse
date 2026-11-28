// The cut: 72 s at 120 BPM (1 beat = 0.5 s = 30 frames). Scene windows come from the final storyboard.
import S01 from './scenes/S01.js';
import S02 from './scenes/S02.js';
import S03 from './scenes/S03.js';
import S04 from './scenes/S04.js';
import S05 from './scenes/S05.js';
import S06 from './scenes/S06.js';
import S07 from './scenes/S07.js';
import S08 from './scenes/S08.js';
import S09 from './scenes/S09.js';
import S10 from './scenes/S10.js';
import S11 from './scenes/S11.js';
import S12 from './scenes/S12.js';
import S13 from './scenes/S13.js';
import S14 from './scenes/S14.js';
import S15 from './scenes/S15.js';
import S16 from './scenes/S16.js';
import S17 from './scenes/S17.js';
import S18 from './scenes/S18.js';
import S19 from './scenes/S19.js';
import S20 from './scenes/S20.js';
import S21 from './scenes/S21.js';
import S22 from './scenes/S22.js';
import S23 from './scenes/S23.js';
import S24 from './scenes/S24.js';
import S25 from './scenes/S25.js';
import S26 from './scenes/S26.js';
import S27 from './scenes/S27.js';
import S28 from './scenes/S28.js';
import S29 from './scenes/S29.js';
import S30 from './scenes/S30.js';
import { hud } from './lib/hud.js';
import { fx } from './lib/fx.js';

export const timeline = {
  bpm: 120,
  duration: 72,
  scenes: [
    { id: 'S01', start: 0, end: 3, mod: S01 },
    { id: 'S02', start: 3, end: 5, mod: S02 },
    { id: 'S03', start: 5, end: 6.5, mod: S03 },
    { id: 'S04', start: 6.5, end: 8.5, mod: S04 },
    { id: 'S05', start: 8.5, end: 11, mod: S05 },
    { id: 'S06', start: 11, end: 14, mod: S06 },
    { id: 'S07', start: 14, end: 16, mod: S07 },
    { id: 'S08', start: 16, end: 18, mod: S08 },
    { id: 'S09', start: 18, end: 20, mod: S09 },
    { id: 'S10', start: 20, end: 22, mod: S10 },
    { id: 'S11', start: 22, end: 26, mod: S11 },
    { id: 'S12', start: 26, end: 27.5, mod: S12 },
    { id: 'S13', start: 27.5, end: 29, mod: S13 },
    { id: 'S14', start: 29, end: 31.5, mod: S14 },
    { id: 'S15', start: 31.5, end: 32, mod: S15 },
    { id: 'S16', start: 32, end: 34, mod: S16 },
    { id: 'S17', start: 34, end: 37, mod: S17 },
    { id: 'S18', start: 37, end: 40, mod: S18 },
    { id: 'S19', start: 40, end: 42, mod: S19 },
    { id: 'S20', start: 42, end: 44, mod: S20 },
    { id: 'S21', start: 44, end: 46, mod: S21 },
    { id: 'S22', start: 46, end: 48, mod: S22 },
    { id: 'S23', start: 48, end: 50, mod: S23 },
    { id: 'S24', start: 50, end: 52, mod: S24 },
    { id: 'S25', start: 52, end: 56, mod: S25 },
    { id: 'S26', start: 56, end: 58, mod: S26 },
    { id: 'S27', start: 58, end: 60, mod: S27 },
    { id: 'S28', start: 60, end: 64, mod: S28 },
    { id: 'S29', start: 64, end: 68, mod: S29 },
    { id: 'S30', start: 68, end: 72, mod: S30 },
    { id: 'hud', start: 0, end: 72, z: 900, mod: hud },
    { id: 'fx', start: 0, end: 72, z: 1000, mod: fx({ grain: 0.035, vignette: 0, boost: [[2, 2.5], [32, 32.5], [60, 60.5]], off: [[31.5, 32]] }) },
  ],
  // The fast cut (~44.5 s): source windows played back to back. Every length is a whole number of
  // beats, so each cut lands on the 120 BPM grid.
  cut: [
    [0, 3], [3, 5], [5, 6.5], [8.5, 11], [11, 14], [14, 16], [22.5, 26], [27.5, 29], [29, 31.5], [31.5, 32],
    [32, 34], [34, 37], [37, 39.5], [40, 42], [46, 48], [60, 64], [64, 66.5], [68, 72],
  ],
  // Sub-frame motion blur windows in source time (render.mjs averages sub-frames here).
  blur: [[5.5, 6.0], [9.75, 10.0], [20.5, 21.0], [32.0, 32.5], [34.0, 34.5], [42.0, 42.5], [43.25, 43.5], [60.0, 60.5]],
};
