"""Soundtrack for the 44 s cut (120 BPM, A minor → A major). All times are OUTPUT seconds of the
edited film; picture hits (2.0, 22.0, 33.5) are sample-exact.

    python audio/score.py      → audio/music.wav (48 kHz, 24-bit stereo, 44.0 s)
"""
from __future__ import annotations

import os
import re
import subprocess
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synth as S  # noqa: E402

DUR = 44.0
BEAT = 0.5
FPS = 60
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "music.wav")

# ----------------------------------------------------------------------------- harmony (output time)
CH = {
    "Am9": [45, 48, 52, 59], "Am": [45, 48, 52], "F": [41, 45, 48, 52], "Fmaj7": [41, 45, 48, 52],
    "C": [48, 52, 55, 59], "G": [43, 47, 50, 57], "E7": [40, 44, 47, 50], "Fadd9": [41, 48, 53, 57, 67],
    "Aadd9": [45, 49, 52, 59, 69],
}
ROOT = {"Am9": 33, "Am": 33, "F": 29, "Fmaj7": 29, "C": 36, "G": 31, "E7": 28, "Fadd9": 29, "Aadd9": 33}
CHORDS = [  # (start, end, chord)
    (3.5, 6.0, "Am9"), (6.0, 8.0, "F"), (8.0, 10.0, "G"), (10.0, 12.0, "Am"), (12.0, 14.0, "F"),
    (14.0, 15.5, "Fmaj7"), (15.5, 17.5, "Am9"), (17.5, 18.0, "Am"), (18.0, 20.0, "F"), (20.0, 21.5, "E7"),
    (22.0, 24.0, "Am"), (24.0, 26.0, "F"), (26.0, 28.0, "C"), (28.0, 29.5, "G"), (29.5, 31.5, "Am"),
    (31.5, 33.25, "G"), (33.5, 35.5, "Fadd9"), (35.5, 36.5, "C"), (36.5, 37.5, "G"), (37.5, 44.0, "Aadd9"),
]


def chord_at(t):
    for a, b, c in CHORDS:
        if a <= t < b:
            return c
    return None


def chime(gain=1.0):
    """The app's notification sound: 0.65·sin 880 + 0.35·sin 1318.5, 180 ms, 12 ms attack, exp(−16t)."""
    n = S.n_of(0.18)
    t = np.arange(n) / S.SR
    env = np.minimum(1, t / 0.012) * np.exp(-16 * t)
    return (0.65 * np.sin(2 * np.pi * 880 * t) + 0.35 * np.sin(2 * np.pi * 1318.5 * t)) * env * gain


def sweep_sine(f0, f1, dur, drive=0.0):
    n = S.n_of(dur)
    p = np.linspace(0, 1, n)
    f = f0 * (f1 / f0) ** p
    y = S.sine(f, n) * S.adsr(n, 0.003, dur * 0.5, 0.3, dur * 0.4)
    return np.tanh(y * (1 + drive)) if drive else y


def sq_dunk(freq=110, dur=0.06):
    n = S.n_of(dur)
    return S.lp(S.square(freq, n), 1800) * S.expdec(n, dur / 3)


def crash(dur=1.8):
    n = S.n_of(dur)
    return S.hp(S.noise(n), 5000) * S.expdec(n, dur / 4)


def chord_stab(chord, dur, cutoff=2400, level=0.5, voices=7):
    out = np.zeros((S.n_of(dur), 2))
    for m in CH[chord]:
        out += S.supersaw(S.midi_hz(m + (12 if m < 50 else 0)), dur, voices=voices, detune=0.18, cutoff=cutoff, env=(0.005, 0.2, 0.85, min(0.4, dur * 0.4)))
    return out * level / len(CH[chord])


def main():
    m = S.Mix(DUR)
    A = m.add

    # ============================================================ 0–3 cold open (S01)
    dr = S.drone(55.0, 3.6, lfo=0.15, cutoff=(150, 1200))
    A(dr, 0.0, 0.32, bus="music")
    for at, g in [(0.0, 0.85), (1.0, 0.85), (2.75, 0.6)]:
        A(S.heartbeat(), at, g)
    A(S.power_on(0.25), 0.5, 0.35)
    A(S.tick(3000, 0.005), 0.5, 0.3)
    A(S.tick(4000, 0.008), 1.25, 0.3)          # blink 1
    A(S.reverse_swell(0.25), 1.75, 0.45)
    A(S.sub_boom(3.0, 70, 32), 2.0, 1.0, verb=0.35)  # HIT 1
    A(crash(1.2), 2.0, 0.25, verb=0.2)
    A(S.bitcrush(S.glitch(0.034, seed=9), 6, 8), 2.5, 0.4)

    # ============================================================ 3–5 rewind (S02)
    A(S.reverse_swell(1.0)[::-1] * np.linspace(1, 0, S.n_of(1.0)), 3.0, 0.35, verb=0.3)
    rew = [round((3.25 + 1.0 * (1 - np.sqrt(1 - (i + 1) / 19))) * FPS) / FPS for i in range(19)]
    for i, at in enumerate(rew):
        A(S.tock(), at, 0.35 - 0.1 * i / 18, pan=0.2 * ((-1) ** i))
    A(S.kick(0.6, 120, 40), 3.5, 0.8)
    A(S.whoosh(0.3, True), 4.5, 0.3)

    # ============================================================ day (S03 S05 S06 S07)
    for k in range(int((14.0 - 5.0) / BEAT)):           # clock motif: a tick every beat
        A(S.tick(2000, 0.006), 5.0 + k * BEAT, 0.12)
    A(sweep_sine(600, 1200, 0.06), 5.25, 0.5)
    A(S.whoosh(0.5, True), 5.5, 0.35)
    A(S.tick(4000, 0.008), 6.0, 0.3)                    # blink 2
    kicks = [6.0] + [8.0 + i * 1.0 for i in range(6)]   # beats 1 & 3; 6.5–8.0 is the typing stop
    for at in kicks:
        A(S.kick(), at, 0.7)
        m.duck(at)
    for i in range(4):                                  # 4 s countdown
        A(S.tock(), 6.5 + i * 0.25, 0.4)
    A(S.blip(3000, 0.4, fm=0.6), 7.5, 0.18)
    A(S.whoosh(0.4, True), 7.5, 0.25)
    A(S.hp(S.whoosh(0.25, True), 2000), 7.75, 0.3)
    A(S.blip(1760, 0.08), 8.0, 0.22)
    A(S.bitcrush(S.glitch(0.5, seed=4), 5, 10) * np.linspace(1, 0, S.n_of(0.5)), 8.25, 0.2)
    # 1/8 pluck arpeggio 6.0–6.5 and 8.0–14.0
    def arp(a, b, step, octave_add=24, cut=1200, gain=0.28, bus="music"):
        t = a
        k = 0
        while t < b - 1e-6:
            c = chord_at(t)
            if c:
                tones = CH[c][:3] + [CH[c][0] + 12]
                note = tones[k % 4] + octave_add
                A(S.pluck(S.midi_hz(note), 0.3, cutoff_peak=cut * 3, cutoff_base=cut * 0.4, decay=0.08), t, gain, pan=0.25 * ((-1) ** k), bus=bus, verb=0.15)
            t += step
            k += 1
    arp(6.0, 6.5, 0.25)
    arp(8.0, 14.0, 0.25)
    for i in range(int((14.0 - 9.0) / 0.25)):          # hats 1/8 from 9.0
        A(S.hat(), 9.0 + i * 0.25, 0.12 if i % 2 else 0.07, pan=0.3)
    for i in range(6):                                  # window switches
        A(S.tick(2600, 0.03), 9.0 + i * 0.25, 0.3)
        A(S.lp(S.noise(S.n_of(0.08)), 1200) * S.expdec(S.n_of(0.08), 0.03), 9.0 + i * 0.25, 0.12)
    A(chime(1.6), 10.5, 1.0, verb=0.25)                 # HOOK speaks
    A(S.pluck(S.midi_hz(81), 0.5), 10.5, 0.3, verb=0.3)
    for at in (12.5, 13.5):                             # clap 2 & 4
        A(S.clap(), at, 0.45, verb=0.15)
    for i in range(8):                                  # bass 1/8
        A(S.bass(S.midi_hz(ROOT["F"]), 0.22), 12.0 + i * 0.25, 0.5, bus="music")
    A(sweep_sine(660, 660, 0.12), 12.25, 0.15)
    A(sweep_sine(990, 990, 0.12), 12.37, 0.15)
    A(sweep_sine(1200, 300, 0.09), 12.5, 0.4)           # it steps out

    # ============================================================ privacy low (S11, 14.0–17.5)
    for i in range(5):                                  # title typing (6 frames a char)
        A(S.tick(2600, 0.02), 14.0 + i * 0.1, 0.15)
    for k in range(int((17.5 - 14.0) / BEAT)):
        A(S.tick(2000, 0.006), 14.0 + k * BEAT, 0.05)
    A(S.tick(4000, 0.008), 14.5, 0.3)                   # blink 3
    A(S.blip(1320, 0.04), 15.0, 0.15)
    A(S.blip(1320, 0.04), 15.033, 0.15)
    A(S.lp(sweep_sine(220, 110, 0.24), 800), 15.5, 0.45)  # eyes close
    A(S.heartbeat(), 15.5, 0.6)
    n = S.n_of(0.2)
    A(S.bp(S.noise(n), 800, 3000) * np.sin(np.linspace(0, np.pi, n)), 15.5, 0.18)
    A(S.bell(880, 2.5), 16.0, 0.3, verb=0.45)

    # ============================================================ night (S13 S14 S15, 17.5–22.0)
    for at in (17.5, 18.5):
        A(S.kick(), at, 0.6)
        m.duck(at)
    for i in range(5):
        A(sq_dunk(), 17.5 + i * 0.25, 0.15)
    A(sweep_sine(120, 60, 0.2), 18.75, 0.4)
    r = S.riser(3.5, 200, 9000, True, 2.2)
    A(r, 18.0, 0.55, verb=0.2)
    for i in range(20):                                 # user types (4 frames a char)
        A(S.tick(2600, 0.02), 19.25 + i * 4 / FPS, 0.18)
    # snare roll 1/8 → 1/16 → 1/32
    t = 19.0
    while t < 21.5 - 1e-6:
        step = 0.25 if t < 20.0 else 0.125 if t < 21.0 else 0.0625
        vel = 0.2 + 0.6 * (t - 19.0) / 2.5
        A(S.snare(0.2), t, vel * 0.6, verb=0.1)
        t += step
    A(S.kick(0.08, 200, 60), 21.0, 0.5)
    A(S.blip(1320, 0.06), 21.5, 0.3)                    # vacuum: only the cursor

    # ============================================================ DROP (22.0–33.25)
    A(S.sub_boom(3.5, 70, 32), 22.0, 1.0, verb=0.3)
    A(crash(), 22.0, 0.55, verb=0.3)
    A(S.clap(), 22.0, 0.6)
    n = S.n_of(0.46)
    A(S.sweep_filter(S.noise(n), np.linspace(400, 2000, n), "lp") * np.sin(np.linspace(0, np.pi, n)), 22.0, 0.4)
    A(S.square(1760, S.n_of(0.05)) * S.expdec(S.n_of(0.05), 0.02), 22.133, 0.12)
    drop_end = 33.25
    t = 22.0
    i = 0
    while t < drop_end - 1e-6:                          # four on the floor
        if not (31.25 <= t < 31.5):
            A(S.kick(), t, 0.9)
            m.duck(t)
        A(S.hat(open_=True), t + 0.25, 0.12, pan=-0.2)
        if i % 2 == 1:
            A(S.clap(), t, 0.42, verb=0.12)
        t += BEAT
        i += 1
    for a, b, c in CHORDS:
        if a >= 22.0 and b <= drop_end + 1e-6:
            A(chord_stab(c, b - a, cutoff=2600, level=0.55), a, 0.6, bus="music", verb=0.15)
            for k in range(int(round((b - a) / 0.25))):
                A(S.bass(S.midi_hz(ROOT[c]), 0.22), a + k * 0.25, 0.55, bus="music")
    arp(22.0, drop_end, 0.125, octave_add=24, cut=2200, gain=0.2)
    # tool-row melody and counters (S17)
    A(S.whoosh(0.5, False), 24.0, 0.3)
    for at, note in zip([24.5, 24.75, 25.25, 25.75, 26.0, 26.25], [81, 84, 88, 81, 84, 86]):
        A(S.blip(S.midi_hz(note), 0.09, fm=0.3), at, 0.25, verb=0.2)
    for k in range(24):
        A(S.tick(3000, 0.01), 24.75 + k * 0.03125, 0.12)
    # 500 → 5000 (S18)
    A(S.whoosh(0.16, True), 27.25, 0.3)
    for k in range(10):
        A(S.tick(3000, 0.01), 27.5 + k * 0.03, 0.12)
    A(chime(1.6), 28.0, 1.0, verb=0.25)
    A(S.kick(0.3, 180, 60), 28.0, 0.5)
    A(S.hp(S.noise(S.n_of(0.25)), 4000) * np.sin(np.linspace(0, np.pi, S.n_of(0.25))), 28.25, 0.08)
    # /goal (S19)
    A(S.bitcrush(S.glitch(0.2, seed=21), 6, 6), 29.5, 0.25)
    for k in range(12):
        A(S.tick(2600, 0.02), 29.5 + k * 3 / FPS, 0.18)
    A(S.tick(2000, 0.015), 30.25, 0.3)
    A(S.kick(0.18, 90, 40), 30.5, 0.6)
    A(S.tock(), 30.5, 0.3)
    A(S.lp(S.square(110, S.n_of(0.08)), 2000) * 0.6 + S.lp(S.square(S.midi_hz(70), S.n_of(0.08)), 2000) * 0.3, 30.75, 0.3)
    A(sweep_sine(180, 90, 0.12), 31.0, 0.3)
    A(S.bell(1318.5, 0.6), 31.25, 0.35, verb=0.3)
    # slash menu (S22)
    A(S.bitcrush(S.glitch(0.2, seed=33), 6, 6), 31.5, 0.25)
    for at, note in zip([31.75, 32.0, 32.25, 32.5, 32.75, 33.0, 33.25], [81, 84, 88, 91, 93, 91, 88]):
        A(S.blip(S.midi_hz(note), 0.08), at, 0.2)
    for k in range(32):
        A(S.tick(3000, 0.01), 31.75 + k * 0.03125, 0.1)
    A(S.blip(2093, 0.06), 32.75, 0.3)
    A(S.riser(1.25, 300, 8000, False, 2.0), 32.0, 0.45)
    A(S.reverse_swell(0.25), 33.25, 0.5)

    # ============================================================ FINAL HIT + slogan (S28, 33.5–37.5)
    A(S.sub_boom(3.5, 72, 30), 33.5, 1.0, verb=0.35)
    A(crash(2.2), 33.5, 0.65, verb=0.35)
    A(S.kick(), 33.5, 1.0)
    A(S.kick(), 33.583, 0.8)
    A(S.clap(), 33.5, 0.65, verb=0.2)
    for at, g in [(33.75, 0.3), (34.0, 0.2)]:
        n = S.n_of(0.3)
        A(S.sine(60, n) * S.expdec(n, 0.1), at, g)
    t = 33.5
    i = 0
    while t < 37.5 - 1e-6:
        if t > 33.5:
            A(S.kick(), t, 0.85)
        m.duck(t)
        if t < 37.0:
            A(S.hat(open_=True), t + 0.25, 0.11, pan=0.2)
            if i % 2 == 1:
                A(S.clap(), t, 0.4, verb=0.12)
        t += BEAT
        i += 1
    for a, b, c in CHORDS:
        if 33.5 <= a < 37.5:
            A(chord_stab(c, b - a, cutoff=6000 if c == "Fadd9" else 3000, level=0.6), a, 0.6, bus="music", verb=0.2)
            for k in range(int(round((b - a) / 0.25))):
                A(S.bass(S.midi_hz(ROOT[c]), 0.22), a + k * 0.25, 0.55, bus="music")
    arp(33.5, 37.0, 0.125, octave_add=24, cut=2600, gain=0.18)
    A(S.tick(4000, 0.008), 34.5, 0.35)                  # blink 4
    A(S.blip(3000, 1.0, fm=0.6), 35.5, 0.12)

    # ============================================================ end card + outro (37.5–44)
    A(S.pad(CH["Aadd9"], 6.5, cutoff=2200, level=0.55, attack=0.05, release=2.0), 37.5, 0.7, bus="music", verb=0.35)
    A(chord_stab("Aadd9", 2.5, cutoff=5000, level=0.45), 37.5, 0.5, bus="music", verb=0.3)
    A(chime(1.4), 37.5, 1.0, verb=0.3)
    for k in range(8):
        note = [88, 85, 83, 81][k % 4]
        A(S.pluck(S.midi_hz(note), 0.4, cutoff_peak=5000, decay=0.1), 37.75 + k * 0.25, 0.16, pan=0.3 * ((-1) ** k), verb=0.35)
    for at in (38.35, 38.75):
        A(S.tick(2600, 0.02), at, 0.15)
    A(S.blip(1760, 0.08), 38.75, 0.15)
    A(S.tick(4000, 0.008), 40.5, 0.35)                  # blink 5
    A(S.pluck(S.midi_hz(81), 0.6), 41.5, 0.25, verb=0.4)
    A(S.pluck(S.midi_hz(88), 0.6), 41.5, 0.2, verb=0.4)
    A(chime(1.2), 42.0, 1.0, verb=0.35)

    # ============================================================ render, stutters, master
    ir = S.make_ir(2.6, 0.02, 6500)
    mix = m.render(duck_buses=("music",), duck_depth=0.5, duck_release=0.2, ir=ir, verb_return=0.3)
    # 1/16 stutter fills before the DROP-B section cuts
    for x in (29.5, 31.5):
        a, b = S.n_of(x - 0.25), S.n_of(x - 0.1875)
        piece = mix[a:b].copy()
        for k in range(4):
            mix[a + k * (b - a): a + (k + 1) * (b - a)] = piece * (0.9 - 0.1 * k)
    # true silence windows (picture vacuum before the two biggest hits)
    # true silence before the DROP (the cursor blip at 21.5 is the only sound in that beat)
    sa, sr, sb = S.n_of(21.56), S.n_of(21.61), S.n_of(22.0)
    mix[sa:sr] *= np.linspace(1, 0, sr - sa)[:, None]
    mix[sr:sb] = 0
    mix = mix[: S.n_of(DUR)]
    fade = S.n_of(0.5)
    mix[-fade:] *= np.linspace(1, 0, fade)[:, None]
    y = S.master(mix * 0.9, target_peak_db=-2.8)
    tmp = OUT + ".tmp.wav"
    S.write_wav(tmp, y)
    lufs = measure(tmp)
    gain = 10 ** ((-14.0 - lufs) / 20)
    # trim 1.2 dB after limiting: keeps inter-sample (true) peaks under −1 dBTP for AAC
    y = S.master(mix * 0.9 * gain, target_peak_db=-2.8) * 10 ** (-1.2 / 20)
    S.write_wav(OUT, y)
    os.remove(tmp)
    print(f"pre {lufs:.1f} LUFS, gain {20 * np.log10(gain):+.1f} dB → {OUT}")
    print(f"final {measure(OUT):.1f} LUFS")


def measure(path):
    r = subprocess.run(["ffmpeg", "-hide_banner", "-nostats", "-i", path, "-af", "ebur128", "-f", "null", "-"], capture_output=True, text=True)
    vals = re.findall(r"I:\s+(-?[\d.]+) LUFS", r.stderr)
    return float(vals[-1])


if __name__ == "__main__":
    main()
