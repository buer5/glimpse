"""Small offline synthesis kit for the promo soundtrack (numpy + scipy, 48 kHz stereo float).

Every instrument returns a mono or stereo float32 array; `Mix` places them on a timeline,
routes sends to a shared reverb, applies sidechain ducking and masters the result.
"""
from __future__ import annotations

import numpy as np
from scipy import signal

SR = 48000
rs = np.random.default_rng(20261127)


# ----------------------------------------------------------------------------- basics

def n_of(sec: float) -> int:
    return max(1, int(round(sec * SR)))


def tt(sec: float) -> np.ndarray:
    return np.arange(n_of(sec)) / SR


def midi_hz(m: float) -> float:
    return 440.0 * 2 ** ((m - 69) / 12)


NOTE = {n: i for i, n in enumerate(["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"])}


def note(name: str) -> float:
    """'A2', 'C#4' → MIDI number."""
    p = name[:-1]
    o = int(name[-1])
    return 12 * (o + 1) + NOTE[p]


def adsr(n: int, a=0.005, d=0.1, s=0.7, r=0.2) -> np.ndarray:
    a_n, d_n, r_n = n_of(a), n_of(d), n_of(r)
    s_n = max(0, n - a_n - d_n - r_n)
    env = np.concatenate([
        np.linspace(0, 1, a_n, endpoint=False),
        np.linspace(1, s, d_n, endpoint=False),
        np.full(s_n, s),
        np.linspace(s, 0, r_n),
    ])
    return env[:n] if len(env) >= n else np.pad(env, (0, n - len(env)))


def expdec(n: int, tau: float) -> np.ndarray:
    return np.exp(-np.arange(n) / (tau * SR))


def phase_of(freq) -> np.ndarray:
    """Integrate a frequency (scalar or per-sample array) into phase (cycles)."""
    f = np.asarray(freq, dtype=np.float64)
    return np.cumsum(f) / SR


def sine(freq, n=None) -> np.ndarray:
    if np.isscalar(freq):
        return np.sin(2 * np.pi * freq * np.arange(n) / SR)
    return np.sin(2 * np.pi * phase_of(freq))


def _polyblep(ph: np.ndarray, dt: np.ndarray) -> np.ndarray:
    out = np.zeros_like(ph)
    m = ph < dt
    x = ph[m] / dt[m]
    out[m] = x + x - x * x - 1
    m2 = ph > 1 - dt
    x = (ph[m2] - 1) / dt[m2]
    out[m2] = x * x + x + x + 1
    return out


def saw(freq, n=None, phase0=0.0) -> np.ndarray:
    f = np.full(n, float(freq)) if np.isscalar(freq) else np.asarray(freq, dtype=np.float64)
    ph = (phase0 + phase_of(f)) % 1.0
    dt = f / SR
    return (2 * ph - 1) - _polyblep(ph, dt)


def square(freq, n=None, pw=0.5) -> np.ndarray:
    f = np.full(n, float(freq)) if np.isscalar(freq) else np.asarray(freq, dtype=np.float64)
    ph = phase_of(f) % 1.0
    dt = f / SR
    s = np.where(ph < pw, 1.0, -1.0)
    s += _polyblep(ph, dt)
    s -= _polyblep((ph - pw) % 1.0, dt)
    return s


def noise(n: int) -> np.ndarray:
    return rs.uniform(-1, 1, n)


def pink(n: int) -> np.ndarray:
    w = rs.standard_normal(n)
    spec = np.fft.rfft(w)
    f = np.fft.rfftfreq(n)
    f[0] = f[1]
    spec /= np.sqrt(f)
    x = np.fft.irfft(spec, n)
    return x / (np.max(np.abs(x)) + 1e-9)


# ----------------------------------------------------------------------------- filters

def _sos(kind, fc, order=2, q=None):
    nyq = SR / 2
    if kind == "bp":
        lo, hi = fc
        return signal.butter(order, [max(10, lo) / nyq, min(hi, nyq * 0.98) / nyq], btype="band", output="sos")
    return signal.butter(order, min(max(10, fc), nyq * 0.98) / nyq, btype={"lp": "low", "hp": "high"}[kind], output="sos")


def lp(x, fc, order=2):
    return signal.sosfilt(_sos("lp", fc, order), x, axis=0)


def hp(x, fc, order=2):
    return signal.sosfilt(_sos("hp", fc, order), x, axis=0)


def bp(x, lo, hi, order=2):
    return signal.sosfilt(_sos("bp", (lo, hi), order), x, axis=0)


def sweep_filter(x: np.ndarray, cutoff: np.ndarray, kind="lp", block=256, order=2) -> np.ndarray:
    """Time-varying Butterworth: cutoff is per-sample (Hz); recomputed every `block` samples."""
    out = np.zeros_like(x)
    zi = None
    for s in range(0, len(x), block):
        e = min(len(x), s + block)
        sos = _sos(kind, float(cutoff[s]), order)
        if zi is None:
            zi = np.zeros((sos.shape[0], 2))
        out[s:e], zi = signal.sosfilt(sos, x[s:e], zi=zi)
    return out


# ----------------------------------------------------------------------------- stereo / fx

def to_stereo(x: np.ndarray, pan: float = 0.0) -> np.ndarray:
    if x.ndim == 2:
        return x
    l = np.cos((pan + 1) * np.pi / 4)
    r = np.sin((pan + 1) * np.pi / 4)
    return np.stack([x * l * np.sqrt(2), x * r * np.sqrt(2)], axis=1)


def widen(x_st: np.ndarray, ms: float = 1.3) -> np.ndarray:
    m = (x_st[:, 0] + x_st[:, 1]) / 2
    s = (x_st[:, 0] - x_st[:, 1]) / 2 * ms
    return np.stack([m + s, m - s], axis=1)


def haas(x: np.ndarray, ms=12.0) -> np.ndarray:
    d = n_of(ms / 1000)
    r = np.concatenate([np.zeros(d), x[:-d]])
    return np.stack([x, r], axis=1)


def make_ir(seconds=2.8, predelay=0.02, damp=6000, tone_decay=None) -> np.ndarray:
    n = n_of(seconds)
    env = np.exp(-np.arange(n) / (seconds / 6.9 * SR))  # −60 dB at `seconds`
    ir = np.stack([pink(n) * env, pink(n) * env], axis=1)
    ir = lp(ir, damp)
    ir = hp(ir, 120)
    ir = np.concatenate([np.zeros((n_of(predelay), 2)), ir])
    return ir / np.sqrt(np.sum(ir ** 2) / 2)


def convolve_st(x_st: np.ndarray, ir: np.ndarray) -> np.ndarray:
    l = signal.fftconvolve(x_st[:, 0], ir[:, 0])
    r = signal.fftconvolve(x_st[:, 1], ir[:, 1])
    return np.stack([l, r], axis=1)


def pingpong(x_st: np.ndarray, delay: float, fb=0.35, mix=0.3, taps=6) -> np.ndarray:
    d = n_of(delay)
    out = x_st.copy()
    out = np.pad(out, ((0, d * taps), (0, 0)))
    src = np.pad(x_st, ((0, d * taps), (0, 0)))
    g = mix
    for k in range(1, taps + 1):
        sh = np.roll(src, d * k, axis=0)
        sh[: d * k] = 0
        if k % 2:
            out[:, 0] += sh[:, 1] * g
        else:
            out[:, 1] += sh[:, 0] * g
        g *= fb
    return out


def bitcrush(x, bits=6, down=8):
    q = 2 ** (bits - 1)
    y = np.round(x * q) / q
    return np.repeat(y[::down], down, axis=0)[: len(x)]


# ----------------------------------------------------------------------------- instruments (mono)

def kick(dur=0.55, f0=160, f1=44, punch=0.035, tone=0.6, click=0.35) -> np.ndarray:
    n = n_of(dur)
    t = np.arange(n) / SR
    f = f1 + (f0 - f1) * np.exp(-t / punch)
    body = np.sin(2 * np.pi * phase_of(f)) * expdec(n, dur * tone / 2.2)
    cl = hp(noise(n), 2500) * expdec(n, 0.004) * click
    return np.tanh((body + cl) * 1.6) / np.tanh(1.6)


def sub_boom(dur=3.5, f0=70, f1=32, noise_amt=0.6) -> np.ndarray:
    """Trailer impact: pitch-dropping sub + filtered noise crack."""
    n = n_of(dur)
    t = np.arange(n) / SR
    f = f1 + (f0 - f1) * np.exp(-t / 0.18)
    body = np.sin(2 * np.pi * phase_of(f)) * expdec(n, dur / 4.5)
    crack = lp(noise(n), 3200) * expdec(n, 0.09) * noise_amt
    thump = kick(min(dur, 0.6), 200, 50, 0.02, 0.8, 0.5)
    out = body * 0.95 + crack
    out[: len(thump)] += thump * 0.7
    return np.tanh(out * 1.4)


def snare(dur=0.35, tone_hz=190) -> np.ndarray:
    n = n_of(dur)
    nz = bp(noise(n), 1500, 9000) * expdec(n, 0.07)
    body = sine(tone_hz, n) * expdec(n, 0.04)
    return nz * 0.8 + body * 0.6


def clap(dur=0.4) -> np.ndarray:
    n = n_of(dur)
    env = np.zeros(n)
    for k, off in enumerate([0.0, 0.011, 0.022, 0.031]):
        s = n_of(off)
        env[s:] += expdec(n - s, 0.006 if k < 3 else 0.09)
    return bp(noise(n), 900, 5200) * env * 0.8


def hat(dur=0.08, open_=False) -> np.ndarray:
    n = n_of(0.45 if open_ else dur)
    return hp(noise(n), 7500, 4) * expdec(n, 0.12 if open_ else 0.018)


def tick(freq=2600, dur=0.03) -> np.ndarray:
    n = n_of(dur)
    return (sine(freq, n) * 0.6 + hp(noise(n), 4000) * 0.4) * expdec(n, 0.004)


def tock(dur=0.06) -> np.ndarray:
    n = n_of(dur)
    return bp(noise(n), 600, 2400) * expdec(n, 0.008) + sine(900, n) * expdec(n, 0.01) * 0.5


def heartbeat(gain=1.0) -> np.ndarray:
    """lub-dub: two low thumps ~0.18 s apart."""
    def thump(f0, d=0.22, amp=1.0):
        n = n_of(d)
        t = np.arange(n) / SR
        f = f0 * (1 + 0.6 * np.exp(-t / 0.02))
        return lp(np.sin(2 * np.pi * phase_of(f)) * adsr(n, 0.004, 0.05, 0.4, 0.12), 300) * amp
    a = thump(58, 0.24, 1.0)
    b = thump(50, 0.26, 0.75)
    out = np.zeros(n_of(0.5))
    out[: len(a)] += a
    s = n_of(0.19)
    out[s : s + len(b)] += b[: len(out) - s]
    return out * gain


def riser(dur=4.0, f_lo=200, f_hi=9000, tonal=True, curve=2.2) -> np.ndarray:
    """Noise riser with an upward filter sweep, optional pitched sweep under it."""
    n = n_of(dur)
    p = np.linspace(0, 1, n) ** curve
    cut = f_lo * (f_hi / f_lo) ** p
    nz = sweep_filter(noise(n), cut, "lp", order=2)
    nz = hp(nz, 150)
    amp = np.linspace(0.05, 1, n) ** 1.6
    out = nz * amp
    if tonal:
        f = 110 * (2 ** (3 * p))
        tone = (saw(f, n) * 0.25 + sine(f * 2, n) * 0.25)
        out += lp(tone, 4000) * amp * 0.5
    return out


def reverse_swell(dur=1.5) -> np.ndarray:
    """Reverse-cymbal style suck-in that ends abruptly (place so it ends on the hit)."""
    n = n_of(dur)
    p = np.linspace(0, 1, n)
    nz = hp(noise(n), 3000) * (p ** 3)
    body = lp(noise(n), 1800) * (p ** 4) * 0.6
    return nz + body


def whoosh(dur=0.7, up=True) -> np.ndarray:
    n = n_of(dur)
    p = np.linspace(0, 1, n)
    env = np.sin(np.pi * p) ** 1.5
    cut = 400 * (14 ** (p if up else 1 - p))
    return sweep_filter(noise(n), cut, "lp") * env * 1.4


def downlifter(dur=2.0) -> np.ndarray:
    n = n_of(dur)
    p = np.linspace(0, 1, n)
    cut = 8000 * (0.03 ** p)
    nz = sweep_filter(noise(n), cut, "lp")
    f = 900 * (0.1 ** p)
    return (nz * 0.8 + sine(f, n) * 0.25) * (1 - p) ** 1.2


def blip(freq=1320, dur=0.12, fm=0.0) -> np.ndarray:
    n = n_of(dur)
    t = np.arange(n) / SR
    mod = np.sin(2 * np.pi * freq * 2 * t) * fm
    return np.sin(2 * np.pi * freq * t + mod) * adsr(n, 0.002, dur * 0.6, 0.0, dur * 0.3)


def typing(dur=1.0, rate=14, seed=3) -> np.ndarray:
    r = np.random.default_rng(seed)
    out = np.zeros(n_of(dur))
    t = 0.0
    while t < dur - 0.03:
        k = bp(noise(n_of(0.025)), 1800 + r.uniform(-400, 900), 7000) * expdec(n_of(0.025), 0.004) * r.uniform(0.5, 1.0)
        s = n_of(t)
        out[s : s + len(k)] += k[: len(out) - s]
        t += r.uniform(0.6, 1.4) / rate
    return out


def glitch(dur=0.3, seed=5) -> np.ndarray:
    r = np.random.default_rng(seed)
    n = n_of(dur)
    out = np.zeros(n)
    pos = 0
    while pos < n:
        ln = n_of(r.uniform(0.008, 0.04))
        kind = r.integers(3)
        if kind == 0:
            seg = square(r.uniform(200, 2400), ln) * 0.5
        elif kind == 1:
            seg = bitcrush(noise(ln), 4, 12) * 0.6
        else:
            seg = np.zeros(ln)
        out[pos : pos + ln] += seg[: max(0, n - pos)][: ln]
        pos += ln
    return out


def bell(freq=880, dur=2.5, ratio=3.5, index=2.2) -> np.ndarray:
    n = n_of(dur)
    t = np.arange(n) / SR
    ienv = expdec(n, dur / 5) * index
    y = np.sin(2 * np.pi * freq * t + ienv * np.sin(2 * np.pi * freq * ratio * t))
    return y * adsr(n, 0.002, 0.1, 0.6, dur * 0.8) * expdec(n, dur / 3)


def power_on(dur=1.2) -> np.ndarray:
    n = n_of(dur)
    p = np.linspace(0, 1, n)
    f = 60 * (2 ** (5 * p ** 1.5))
    y = sine(f, n) * 0.6 + saw(f * 0.5, n) * 0.15
    return lp(y, 5000) * (p ** 0.5) * (1 - p) ** 0.3


# ----------------------------------------------------------------------------- tonal (mono or stereo)

def supersaw(freq: float, dur: float, voices=7, detune=0.18, cutoff=2400, env=(0.4, 0.3, 0.8, 0.8)) -> np.ndarray:
    """Detuned saw stack → stereo array."""
    n = n_of(dur)
    L = np.zeros(n)
    R = np.zeros(n)
    for v in range(voices):
        d = (v - (voices - 1) / 2) / ((voices - 1) / 2) if voices > 1 else 0
        f = freq * 2 ** (d * detune / 12)
        w = saw(f, n, phase0=rs.uniform())
        pan = d * 0.8
        L += w * np.cos((pan + 1) * np.pi / 4)
        R += w * np.sin((pan + 1) * np.pi / 4)
    a, dcy, s, r = env
    e = adsr(n, a, dcy, s, r)
    st = np.stack([L, R], axis=1) / voices * 1.6
    st = lp(st, cutoff)
    return st * e[:, None]


def pad(chord_midis, dur, cutoff=1800, level=0.5, attack=1.2, release=1.5, detune=0.14) -> np.ndarray:
    out = np.zeros((n_of(dur), 2))
    for m in chord_midis:
        out += supersaw(midi_hz(m), dur, voices=5, detune=detune, cutoff=cutoff, env=(attack, 0.5, 0.85, release))
    return out * level / max(1, len(chord_midis)) * 2


def pluck(freq, dur=0.35, cutoff_peak=6000, cutoff_base=500, decay=0.12) -> np.ndarray:
    n = n_of(dur)
    w = saw(freq, n) * 0.6 + square(freq * 1.005, n, 0.3) * 0.4
    cut = cutoff_base + (cutoff_peak - cutoff_base) * expdec(n, decay)
    y = sweep_filter(w, cut, "lp", block=128)
    return y * adsr(n, 0.002, decay * 1.2, 0.25, dur * 0.4)


def bass(freq, dur, cutoff=420, drive=1.5) -> np.ndarray:
    n = n_of(dur)
    y = saw(freq, n) * 0.6 + sine(freq / 2, n) * 0.7 + square(freq, n, 0.5) * 0.2
    y = lp(y, cutoff, 4)
    y = np.tanh(y * drive)
    return y * adsr(n, 0.004, 0.08, 0.85, 0.06)


def drone(freq, dur, lfo=0.07, cutoff=(150, 900)) -> np.ndarray:
    n = n_of(dur)
    t = np.arange(n) / SR
    y = saw(freq, n) * 0.5 + saw(freq * 1.004, n) * 0.5 + sine(freq / 2, n) * 0.6
    cut = cutoff[0] + (cutoff[1] - cutoff[0]) * (0.5 + 0.5 * np.sin(2 * np.pi * lfo * t - np.pi / 2))
    return sweep_filter(y, cut, "lp", block=512) * adsr(n, 2.0, 0.5, 1.0, 2.0)


# ----------------------------------------------------------------------------- mixer

class Mix:
    """Timeline mixer with named buses, a shared reverb send and kick-driven sidechain."""

    def __init__(self, seconds: float):
        self.n = n_of(seconds) + n_of(6)  # tail room for reverb
        self.buses: dict[str, np.ndarray] = {}
        self.send = np.zeros((self.n, 2))
        self.duck_times: list[float] = []

    def bus(self, name: str) -> np.ndarray:
        if name not in self.buses:
            self.buses[name] = np.zeros((self.n, 2))
        return self.buses[name]

    def add(self, sig: np.ndarray, at: float, gain=1.0, pan=0.0, bus="main", verb=0.0):
        st = to_stereo(sig, pan) * gain
        s = n_of(at) if at > 0 else 0
        e = min(self.n, s + len(st))
        if e <= s:
            return
        b = self.bus(bus)
        b[s:e] += st[: e - s]
        if verb:
            self.send[s:e] += st[: e - s] * verb

    def duck(self, at: float):
        self.duck_times.append(at)

    def render(self, duck_buses=("music",), duck_depth=0.55, duck_release=0.22, ir=None, verb_return=0.35):
        env = np.ones(self.n)
        for at in self.duck_times:
            s = n_of(at)
            ln = n_of(duck_release * 2.5)
            e = min(self.n, s + ln)
            curve = 1 - duck_depth * np.exp(-np.arange(e - s) / (duck_release * SR))
            env[s:e] = np.minimum(env[s:e], curve)
        out = np.zeros((self.n, 2))
        for name, b in self.buses.items():
            out += b * (env[:, None] if name in duck_buses else 1)
        if ir is None:
            ir = make_ir()
        wet = convolve_st(self.send, ir)[: self.n]
        out += wet * verb_return
        return out


def master(x: np.ndarray, target_peak_db=-1.0, drive=1.15) -> np.ndarray:
    x = hp(x, 28)
    x = np.tanh(x * drive) / np.tanh(drive)
    # simple look-ahead peak limiter
    peak = 10 ** (target_peak_db / 20)
    a = np.max(np.abs(x), axis=1)
    win = n_of(0.004)
    env = signal.convolve(np.maximum(a / peak, 1.0), np.ones(win) / win, mode="same")
    rel = n_of(0.08)
    g = np.ones_like(env)
    cur = 1.0
    for i in range(0, len(env), 64):
        tgt = 1.0 / max(1.0, float(np.max(env[i : i + 64])))
        cur = tgt if tgt < cur else cur + (tgt - cur) * (64 / rel)
        g[i : i + 64] = cur
    y = x * g[:, None]
    return np.clip(y, -peak, peak)


def write_wav(path: str, x: np.ndarray):
    import soundfile as sf
    sf.write(path, x.astype(np.float32), SR, subtype="PCM_24")
