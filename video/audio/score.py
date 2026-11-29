"""Soundtrack for the 47.5 s 9:16 cut (120 BPM, A minor → A major). All times are OUTPUT seconds of
the edited film; picture hits (2.0 cold open, 21.5 drop, 38.5 final) are sample-exact.

    python audio/score.py      → audio/music.wav (48 kHz, 24-bit stereo, 47.5 s)
"""
from __future__ import annotations

import os
import re
import subprocess
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import synth as S  # noqa: E402

DUR = 47.5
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
    (3.5, 6.0, "Am9"), (6.0, 8.0, "F"), (8.0, 10.0, "G"), (10.0, 11.5, "Am"), (11.5, 13.5, "F"),
    (13.5, 15.0, "Fmaj7"), (15.0, 17.0, "Am9"), (17.0, 17.5, "Am"), (17.5, 19.5, "F"), (19.5, 21.0, "E7"),
    # the drop: two rounds of Am F C G, then the reminder bar
    (21.5, 23.5, "Am"), (23.5, 25.5, "F"), (25.5, 27.5, "C"), (27.5, 28.5, "G"),
    (28.5, 30.5, "Am"), (30.5, 32.5, "F"), (32.5, 34.0, "C"), (34.0, 36.0, "G"),
    (36.0, 37.25, "Am"), (37.25, 38.25, "G"),
    (38.5, 40.5, "Fadd9"), (40.5, 41.5, "C"), (41.5, 42.0, "G"), (42.0, 47.5, "Aadd9"),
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

    def typing(at, n, every):
        for i in range(n):
            A(S.tick(2600, 0.02), at + i * every, 0.16)

    # ============================================================ 0–3 cold open (S01)
    A(S.drone(55.0, 3.6, lfo=0.15, cutoff=(150, 1200)), 0.0, 0.32, bus="music")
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

    # ============================================================ day (S03 5.0, S05 6.5, S06 9.0, S07 11.5)
    for k in range(int((13.5 - 5.0) / BEAT)):           # clock motif: a tick every beat
        A(S.tick(2000, 0.006), 5.0 + k * BEAT, 0.12)
    A(sweep_sine(600, 1200, 0.06), 5.25, 0.5)
    A(S.whoosh(0.5, True), 5.5, 0.35)
    A(S.tick(4000, 0.008), 6.0, 0.3)                    # blink 2
    for at in [6.0, 8.0, 9.0, 10.0, 11.0, 11.5, 12.5]:  # 6.5–8.0 is the typing stop
        A(S.kick(), at, 0.7)
        m.duck(at)
    for i in range(4):                                  # 4 s countdown
        A(S.tock(), 6.5 + i * 0.25, 0.4)
    A(S.blip(3000, 0.4, fm=0.6), 7.5, 0.18)
    A(S.whoosh(0.4, True), 7.5, 0.25)
    A(S.hp(S.whoosh(0.25, True), 2000), 7.75, 0.3)
    A(S.blip(1760, 0.08), 8.0, 0.22)
    A(S.bitcrush(S.glitch(0.5, seed=4), 5, 10) * np.linspace(1, 0, S.n_of(0.5)), 8.25, 0.2)
    arp(6.0, 6.5, 0.25)
    arp(8.0, 13.5, 0.25)
    for i in range(int((13.5 - 9.0) / 0.25)):          # hats 1/8 from 9.0
        A(S.hat(), 9.0 + i * 0.25, 0.12 if i % 2 else 0.07, pan=0.3)
    for i in range(6):                                  # window switches
        A(S.tick(2600, 0.03), 9.0 + i * 0.25, 0.3)
        A(S.lp(S.noise(S.n_of(0.08)), 1200) * S.expdec(S.n_of(0.08), 0.03), 9.0 + i * 0.25, 0.12)
    A(chime(1.6), 10.5, 1.0, verb=0.25)                 # HOOK speaks
    A(S.pluck(S.midi_hz(81), 0.5), 10.5, 0.3, verb=0.3)
    for at in (12.0, 13.0):                             # clap 2 & 4
        A(S.clap(), at, 0.45, verb=0.15)
    for i in range(8):                                  # bass 1/8
        A(S.bass(S.midi_hz(ROOT["F"]), 0.22), 11.5 + i * 0.25, 0.5, bus="music")
    A(sweep_sine(660, 660, 0.12), 11.75, 0.15)
    A(sweep_sine(990, 990, 0.12), 11.87, 0.15)
    A(sweep_sine(1200, 300, 0.09), 12.0, 0.4)           # it steps out

    # ============================================================ privacy low (S11, 13.5–17.0)
    for i in range(5):                                  # title typing (6 frames a char)
        A(S.tick(2600, 0.02), 13.5 + i * 0.1, 0.15)
    for k in range(int((17.0 - 13.5) / BEAT)):
        A(S.tick(2000, 0.006), 13.5 + k * BEAT, 0.05)
    A(S.tick(4000, 0.008), 14.0, 0.3)                   # blink 3
    A(S.blip(1320, 0.04), 14.5, 0.15)
    A(S.blip(1320, 0.04), 14.533, 0.15)
    A(S.lp(sweep_sine(220, 110, 0.24), 800), 15.0, 0.45)  # eyes close
    A(S.heartbeat(), 15.0, 0.6)
    n = S.n_of(0.2)
    A(S.bp(S.noise(n), 800, 3000) * np.sin(np.linspace(0, np.pi, n)), 15.0, 0.18)
    A(S.bell(880, 2.5), 15.5, 0.3, verb=0.45)

    # ============================================================ night (S13 17.0, S14 18.5, S15 21.0)
    for at in (17.0, 18.0):
        A(S.kick(), at, 0.6)
        m.duck(at)
    for i in range(5):
        A(sq_dunk(), 17.0 + i * 0.25, 0.15)
    A(sweep_sine(120, 60, 0.2), 18.25, 0.4)
    A(S.riser(3.5, 200, 9000, True, 2.2), 17.5, 0.55, verb=0.2)
    typing(18.75, 20, 4 / FPS)                          # the user types
    t = 18.5                                            # snare roll 1/8 → 1/16 → 1/32
    while t < 21.0 - 1e-6:
        step = 0.25 if t < 19.5 else 0.125 if t < 20.5 else 0.0625
        vel = 0.2 + 0.6 * (t - 18.5) / 2.5
        A(S.snare(0.2), t, vel * 0.6, verb=0.1)
        t += step
    A(S.kick(0.08, 200, 60), 20.5, 0.5)                 # send
    A(S.blip(1320, 0.06), 21.0, 0.3)                    # vacuum: only the cursor

    # ============================================================ DROP (21.5–38.25)
    DROP = 21.5
    A(S.sub_boom(3.5, 70, 32), DROP, 1.0, verb=0.3)
    A(crash(), DROP, 0.55, verb=0.3)
    A(S.clap(), DROP, 0.6)
    n = S.n_of(0.46)
    A(S.sweep_filter(S.noise(n), np.linspace(400, 2000, n), "lp") * np.sin(np.linspace(0, np.pi, n)), DROP, 0.4)
    A(S.square(1760, S.n_of(0.05)) * S.expdec(S.n_of(0.05), 0.02), DROP + 0.133, 0.12)
    drop_end = 38.25
    rests = [(33.75, 34.0), (36.75, 37.25)]             # kick drops before the slash fill and under the time-lapse
    t = DROP
    i = 0
    while t < drop_end - 1e-6:                          # four on the floor
        if not any(a <= t < b for a, b in rests):
            A(S.kick(), t, 0.9)
            m.duck(t)
            A(S.hat(open_=True), t + 0.25, 0.12, pan=-0.2)
            if i % 2 == 1:
                A(S.clap(), t, 0.42, verb=0.12)
        t += BEAT
        i += 1
    for a, b, c in CHORDS:
        if a >= DROP and b <= drop_end + 1e-6:
            A(chord_stab(c, b - a, cutoff=2600, level=0.55), a, 0.6, bus="music", verb=0.15)
            for k in range(int(round((b - a) / 0.25))):
                A(S.bass(S.midi_hz(ROOT[c]), 0.22), a + k * 0.25, 0.55, bus="music")
    arp(DROP, 36.75, 0.125, octave_add=24, cut=2200, gain=0.2)
    # S17 23.5: reads the logs — tool-row melody and the ×12 counter
    A(S.whoosh(0.5, False), 23.5, 0.3)
    for at, note in zip([24.0, 24.25, 24.75, 25.25, 25.5, 25.75], [81, 84, 88, 81, 84, 86]):
        A(S.blip(S.midi_hz(note), 0.09, fm=0.3), at, 0.25, verb=0.2)
    for k in range(24):
        A(S.tick(3000, 0.01), 24.25 + k * 0.03125, 0.12)
    # S18 26.0: 500 → 5000
    A(S.whoosh(0.16, True), 26.25, 0.3)
    for k in range(10):
        A(S.tick(3000, 0.01), 26.5 + k * 0.03, 0.12)
    A(chime(1.6), 27.0, 1.0, verb=0.25)
    A(S.kick(0.3, 180, 60), 27.0, 0.5)
    A(S.hp(S.noise(S.n_of(0.25)), 4000) * np.sin(np.linspace(0, np.pi, S.n_of(0.25))), 27.25, 0.08)
    # S20 28.5: the diff opens red then green; the pointer settles on 撤销
    A(S.tick(2600, 0.02), 28.65, 0.3)
    A(S.blip(S.midi_hz(69), 0.1), 29.15, 0.3)
    A(S.blip(S.midi_hz(81), 0.1), 29.217, 0.3)
    A(S.whoosh(0.35, False), 29.45, 0.22)
    A(S.tick(3200, 0.015), 29.9, 0.35)
    # S21 30.5: the mode menu, five rows walked, Turbo asks first
    A(S.tick(2600, 0.02), 30.62, 0.35)
    A(S.blip(2093, 0.05), 30.65, 0.15)
    for k, note in enumerate([76, 79, 81, 84, 88]):
        A(S.blip(S.midi_hz(note), 0.08, fm=0.2), 30.9 + k * 0.2, 0.22 + 0.04 * k, pan=0.15 * ((-1) ** k))
    A(S.tick(2600, 0.02), 31.9, 0.35)
    A(sweep_sine(880, 660, 0.09), 31.92, 0.25)
    A(sweep_sine(880, 660, 0.09), 32.04, 0.2)
    # S24 32.5: /remember, saved
    typing(32.5, 22, 2 / FPS)
    A(S.blip(1760, 0.06), 33.25, 0.3)
    A(S.bell(1318.5, 0.8), 33.27, 0.25, verb=0.3)
    # S22 34.0: the slash menu, 30+
    A(S.bitcrush(S.glitch(0.2, seed=33), 6, 6), 34.0, 0.25)
    for at, note in zip([34.25, 34.5, 34.75, 35.0, 35.25, 35.5, 35.75], [81, 84, 88, 91, 93, 91, 88]):
        A(S.blip(S.midi_hz(note), 0.08), at, 0.2)
    for k in range(32):
        A(S.tick(3000, 0.01), 34.25 + k * 0.03125, 0.1)
    A(S.blip(2093, 0.06), 35.25, 0.3)
    # S23 36.0: /remind, the night runs out, the reminder rings at 37.25
    typing(36.0, 19, 2 / FPS)
    A(S.blip(1760, 0.06), 36.7, 0.25)
    A(S.whoosh(0.3, False), 36.8, 0.3)
    for k in range(9):                                  # the clock spins 03:16 → 09:30
        A(S.tock(), 36.75 + k * 0.0625, 0.18 + 0.02 * k, pan=0.2 * ((-1) ** k))
    A(chime(1.8), 37.25, 1.0, verb=0.3)
    A(S.kick(0.3, 180, 60), 37.25, 0.6)
    A(S.riser(1.0, 300, 8000, False, 2.0), 37.25, 0.45)
    A(S.reverse_swell(0.25), 38.25, 0.5)

    # ============================================================ FINAL HIT + slogan (S28, 38.5–42.0)
    HIT = 38.5
    A(S.sub_boom(3.5, 72, 30), HIT, 1.0, verb=0.35)
    A(crash(2.2), HIT, 0.65, verb=0.35)
    A(S.kick(), HIT, 1.0)
    A(S.kick(), HIT + 0.083, 0.8)
    A(S.clap(), HIT, 0.65, verb=0.2)
    for at, g in [(HIT + 0.25, 0.3), (HIT + 0.5, 0.2)]:
        n = S.n_of(0.3)
        A(S.sine(60, n) * S.expdec(n, 0.1), at, g)
    t = HIT
    i = 0
    while t < 42.0 - 1e-6:
        if t > HIT:
            A(S.kick(), t, 0.85)
        m.duck(t)
        if t < 41.5:
            A(S.hat(open_=True), t + 0.25, 0.11, pan=0.2)
            if i % 2 == 1:
                A(S.clap(), t, 0.4, verb=0.12)
        t += BEAT
        i += 1
    for a, b, c in CHORDS:
        if HIT <= a < 42.0:
            A(chord_stab(c, b - a, cutoff=6000 if c == "Fadd9" else 3000, level=0.6), a, 0.6, bus="music", verb=0.2)
            for k in range(int(round((b - a) / 0.25))):
                A(S.bass(S.midi_hz(ROOT[c]), 0.22), a + k * 0.25, 0.55, bus="music")
    arp(HIT, 41.5, 0.125, octave_add=24, cut=2600, gain=0.18)
    A(S.tick(4000, 0.008), 39.5, 0.35)                  # blink 4
    A(S.blip(3000, 1.0, fm=0.6), 40.5, 0.12)

    # ============================================================ end card + outro (42.0–47.5)
    A(S.pad(CH["Aadd9"], 5.5, cutoff=2200, level=0.55, attack=0.05, release=2.0), 42.0, 0.7, bus="music", verb=0.35)
    A(chord_stab("Aadd9", 2.5, cutoff=5000, level=0.45), 42.0, 0.5, bus="music", verb=0.3)
    A(chime(1.4), 42.0, 1.0, verb=0.3)
    for k in range(8):
        note = [88, 85, 83, 81][k % 4]
        A(S.pluck(S.midi_hz(note), 0.4, cutoff_peak=5000, decay=0.1), 42.25 + k * 0.25, 0.16, pan=0.3 * ((-1) ** k), verb=0.35)
    for at in (42.85, 43.25):
        A(S.tick(2600, 0.02), at, 0.15)
    A(S.blip(1760, 0.08), 43.25, 0.15)
    A(S.tick(4000, 0.008), 45.0, 0.35)                  # blink 5
    A(S.pluck(S.midi_hz(81), 0.6), 45.75, 0.25, verb=0.4)
    A(S.pluck(S.midi_hz(88), 0.6), 45.75, 0.2, verb=0.4)
    A(chime(1.2), 46.25, 1.0, verb=0.35)

    # ============================================================ render, stutters, master
    ir = S.make_ir(2.6, 0.02, 6500)
    mix = m.render(duck_buses=("music",), duck_depth=0.5, duck_release=0.2, ir=ir, verb_return=0.3)
    # 1/16 stutter fills into the diff (S20) and the slash menu (S22)
    for x in (28.5, 34.0):
        a, b = S.n_of(x - 0.25), S.n_of(x - 0.1875)
        piece = mix[a:b].copy()
        for k in range(4):
            mix[a + k * (b - a): a + (k + 1) * (b - a)] = piece * (0.9 - 0.1 * k)
    # true silence before the DROP (the cursor blip at 21.0 is the only sound in that beat)
    sa, sr, sb = S.n_of(21.06), S.n_of(21.11), S.n_of(21.5)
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
