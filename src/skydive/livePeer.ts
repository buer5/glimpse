import { api, type LivePeerNews } from "../shared/ipc";

/** Longer than this and the network lets no WebRTC through. */
const PATIENCE_MS = 6000;
/** What may lie in the channel before more is handed to it. A picture that waits can still be replaced by a newer one. */
const WAITING_BYTES = 64 * 1024;

type Message = { text: string; picture: boolean };

/** The WebRTC side of a live session. The page has WebRTC; the key, and what is said, stay with the app. */
class Peer {
  private pc = new RTCPeerConnection();
  private channel = this.pc.createDataChannel("oai-events");
  private audio = new AudioContext({ sampleRate: 16000 });
  private voice = this.audio.createMediaStreamDestination();
  private waiting: Message[] = [];
  private played = 0;
  private closed = false;

  constructor(readonly id: number) {}

  async open() {
    void this.audio.resume();
    this.pc.addTrack(this.voice.stream.getAudioTracks()[0], this.voice.stream);
    this.channel.bufferedAmountLowThreshold = WAITING_BYTES;
    this.channel.onbufferedamountlow = () => this.pump();
    this.channel.onmessage = (e) => void api.livePeerHeard(this.id, String(e.data));
    this.channel.onclose = () => this.broke();
    this.pc.onconnectionstatechange = () => this.pc.connectionState === "failed" && this.broke();
    const opened = new Promise<void>((resolve, reject) => {
      this.channel.onopen = () => resolve();
      window.setTimeout(() => reject(new Error("WebRTC 太久没有接通")), PATIENCE_MS);
    });
    try {
      // The API has an address of its own that everyone can reach, so ours need not be found out first.
      const offer = await this.pc.createOffer();
      await this.pc.setLocalDescription(offer);
      const answer = await api.livePeerAnswer(this.id, offer.sdp!);
      await this.pc.setRemoteDescription({ type: "answer", sdp: answer });
      await opened;
      await api.livePeerUp(this.id, this.pc.sctp?.maxMessageSize ?? 0);
    } catch (e) {
      opened.catch(() => {});
      if (!this.closed) await api.livePeerUp(this.id, 0, e instanceof Error ? e.message : String(e));
      this.close();
    }
  }

  send(text: string, picture: boolean) {
    if (picture) this.waiting = this.waiting.filter((m) => !m.picture);
    this.waiting.push({ text, picture });
    this.pump();
  }

  private pump() {
    while (this.waiting.length && this.channel.readyState === "open" && this.channel.bufferedAmount <= WAITING_BYTES) {
      this.channel.send(this.waiting.shift()!.text);
    }
  }

  /** Plays 16 kHz PCM into the track, one piece right after the other. */
  sound(base64: string) {
    const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
    const samples = new Int16Array(bytes.buffer);
    if (!samples.length) return;
    const buffer = this.audio.createBuffer(1, samples.length, 16000);
    buffer.getChannelData(0).set(Float32Array.from(samples, (s) => s / 32768));
    const source = this.audio.createBufferSource();
    source.buffer = buffer;
    source.connect(this.voice);
    this.played = Math.max(this.played, this.audio.currentTime + 0.02);
    source.start(this.played);
    this.played += buffer.duration;
  }

  private broke() {
    if (!this.closed) void api.livePeerDown(this.id);
    this.close();
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    this.pc.close();
    void this.audio.close();
  }
}

/** Opens and closes connections as the app asks for them, for as long as the page is there. */
export function serveLivePeer(): () => void {
  let peer: Peer | null = null;
  const open = (id: number) => {
    if (peer && peer.id >= id) return;
    peer?.close();
    peer = new Peer(id);
    void peer.open();
  };
  const hear = ({ id, kind, data }: LivePeerNews) => {
    if (kind === "open") return open(id);
    if (peer?.id !== id) return;
    if (kind === "sound") peer.sound(data);
    else if (kind === "close") peer.close();
    else peer.send(data, kind === "picture");
  };
  const off = api.onLivePeer(hear);
  // It may have been asked for before this page was there.
  void off.then(() => api.livePeerWanted()).then((id) => id !== null && open(id));
  return () => {
    void off.then((f) => f());
    peer?.close();
  };
}
