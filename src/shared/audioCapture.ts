export interface MicRecorderHandle {
  stop: () => Promise<string>;
  cancel: () => void;
}

const TARGET_SAMPLE_RATE = 16000;

function downsampleToInt16(input: Float32Array, inputRate: number): Int16Array {
  if (inputRate <= TARGET_SAMPLE_RATE) {
    const out = new Int16Array(input.length);
    for (let i = 0; i < input.length; i++) {
      const s = Math.max(-1, Math.min(1, input[i]));
      out[i] = s < 0 ? s * 0x8000 : s * 0x7fff;
    }
    return out;
  }
  const ratio = inputRate / TARGET_SAMPLE_RATE;
  const outLen = Math.max(1, Math.floor(input.length / ratio));
  const out = new Int16Array(outLen);
  let offsetResult = 0;
  let offsetBuffer = 0;
  while (offsetResult < outLen) {
    const nextOffsetBuffer = Math.min(input.length, Math.round((offsetResult + 1) * ratio));
    let accum = 0;
    let count = 0;
    for (let i = offsetBuffer; i < nextOffsetBuffer; i++) {
      accum += input[i];
      count++;
    }
    const sample = count > 0 ? accum / count : 0;
    const clamped = Math.max(-1, Math.min(1, sample));
    out[offsetResult] = clamped < 0 ? clamped * 0x8000 : clamped * 0x7fff;
    offsetResult++;
    offsetBuffer = nextOffsetBuffer;
  }
  return out;
}

function encodeWavBase64(chunks: Float32Array[], inputSampleRate: number): string {
  const totalLen = chunks.reduce((sum, c) => sum + c.length, 0);
  const merged = new Float32Array(totalLen);
  let offset = 0;
  for (const c of chunks) {
    merged.set(c, offset);
    offset += c.length;
  }
  const pcm = downsampleToInt16(merged, inputSampleRate);
  const dataBytes = pcm.length * 2;
  const buffer = new ArrayBuffer(44 + dataBytes);
  const view = new DataView(buffer);

  const writeStr = (pos: number, s: string) => {
    for (let i = 0; i < s.length; i++) view.setUint8(pos + i, s.charCodeAt(i));
  };

  writeStr(0, "RIFF");
  view.setUint32(4, 36 + dataBytes, true);
  writeStr(8, "WAVE");
  writeStr(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // Mono
  view.setUint32(24, TARGET_SAMPLE_RATE, true);
  view.setUint32(28, TARGET_SAMPLE_RATE * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, "data");
  view.setUint32(40, dataBytes, true);

  let bytePos = 44;
  for (let i = 0; i < pcm.length; i++) {
    view.setInt16(bytePos, pcm[i], true);
    bytePos += 2;
  }

  const bytes = new Uint8Array(buffer);
  let binary = "";
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

export async function startMicRecorder(opts: {
  autoStopOnSilence?: boolean;
  silenceMs?: number;
  maxDurationMs?: number;
  onLevels?: (bars: number[]) => void;
  onSpeechDetected?: () => void;
  onAutoStop?: (wavBase64: string) => void;
}): Promise<MicRecorderHandle> {
  if (!navigator.mediaDevices?.getUserMedia) {
    throw new Error("当前环境不支持麦克风录音，请检查系统麦克风权限");
  }

  const stream = await navigator.mediaDevices.getUserMedia({
    audio: {
      channelCount: 1,
      echoCancellation: true,
      noiseSuppression: true,
      autoGainControl: true,
    },
  });

  const AudioCtx = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
  const ctx = new AudioCtx();
  const source = ctx.createMediaStreamSource(stream);
  const analyser = ctx.createAnalyser();
  analyser.fftSize = 64;
  const processor = ctx.createScriptProcessor(4096, 1, 1);
  const zeroGain = ctx.createGain();
  zeroGain.gain.value = 0;

  source.connect(analyser);
  source.connect(processor);
  processor.connect(zeroGain);
  zeroGain.connect(ctx.destination);

  const chunks: Float32Array[] = [];
  const freqData = new Uint8Array(analyser.frequencyBinCount);
  let closed = false;
  let rafId = 0;
  let maxTimer = 0;
  let speechSeen = false;
  let lastSpeechAt = Date.now();
  const startedAt = Date.now();
  const silenceMs = opts.silenceMs ?? 1200;
  const maxDurationMs = opts.maxDurationMs ?? 25000;

  const cleanup = () => {
    if (closed) return;
    closed = true;
    if (rafId) window.cancelAnimationFrame(rafId);
    if (maxTimer) window.clearTimeout(maxTimer);
    processor.onaudioprocess = null;
    try {
      source.disconnect();
      analyser.disconnect();
      processor.disconnect();
      zeroGain.disconnect();
    } catch {
      // Ignore disconnect errors during teardown.
    }
    stream.getTracks().forEach((t) => t.stop());
    ctx.close().catch(() => {});
  };

  const finalize = (): string => {
    const rate = ctx.sampleRate || 48000;
    cleanup();
    return encodeWavBase64(chunks, rate);
  };

  processor.onaudioprocess = (ev) => {
    if (closed) return;
    const input = ev.inputBuffer.getChannelData(0);
    chunks.push(new Float32Array(input));

    let sumSq = 0;
    for (let i = 0; i < input.length; i++) sumSq += input[i] * input[i];
    const rms = Math.sqrt(sumSq / input.length);
    const now = Date.now();

    if (rms > 0.018) {
      if (!speechSeen) {
        speechSeen = true;
        opts.onSpeechDetected?.();
      }
      lastSpeechAt = now;
    } else if (
      opts.autoStopOnSilence &&
      ((speechSeen && now - lastSpeechAt >= silenceMs) || (!speechSeen && now - startedAt >= 6500))
    ) {
      const wav = finalize();
      opts.onAutoStop?.(wav);
    }
  };

  if (opts.onLevels) {
    const tick = () => {
      if (closed) return;
      analyser.getByteFrequencyData(freqData);
      const bars: number[] = [];
      for (let i = 0; i < 8; i++) {
        const val = freqData[Math.min(freqData.length - 1, i * 2 + 1)] ?? 0;
        bars.push(Math.max(0.18, Math.min(1, val / 180)));
      }
      opts.onLevels?.(bars);
      rafId = window.requestAnimationFrame(tick);
    };
    rafId = window.requestAnimationFrame(tick);
  }

  if (opts.autoStopOnSilence) {
    maxTimer = window.setTimeout(() => {
      if (closed) return;
      const wav = finalize();
      opts.onAutoStop?.(wav);
    }, maxDurationMs);
  }

  return {
    stop: async () => finalize(),
    cancel: () => cleanup(),
  };
}
