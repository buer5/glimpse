import { useState } from "react";
import { api } from "../../shared/ipc";
import type { HardwareProfile, LocalEndpointProbe, LocalModelSpec } from "../../shared/types";
import { Group, Row } from "./settingsUi";

const KIND_LABEL: Record<LocalModelSpec["kind"], string> = {
  kws: "唤醒",
  asr: "识别",
  tts: "合成",
  vision: "视觉",
  control: "操控",
};

/** Hardware detection, local model catalog, and Ollama / llama.cpp / vLLM endpoint probe. */
export function LocalModelsGroup() {
  const [hw, setHw] = useState<HardwareProfile | null>(null);
  const [models, setModels] = useState<LocalModelSpec[]>([]);
  const [probes, setProbes] = useState<LocalEndpointProbe[]>([]);
  const [loading, setLoading] = useState(false);
  const [probing, setProbing] = useState(false);
  const [note, setNote] = useState("");

  const inspect = async () => {
    setLoading(true);
    setNote("");
    try {
      const [h, m] = await Promise.all([api.detectHardware(), api.listLocalModels()]);
      setHw(h);
      setModels(m);
    } catch (e) {
      setNote(String(e));
    } finally {
      setLoading(false);
    }
  };

  const probe = async () => {
    setProbing(true);
    setNote("");
    try {
      const res = await api.probeLocalModelEndpoints();
      setProbes(res);
      const online = res.filter((p) => p.online).length;
      setNote(online > 0 ? `检测到 ${online} 个可用本地推理服务` : "当前未检测到运行中的本地推理服务");
    } catch (e) {
      setNote(String(e));
    } finally {
      setProbing(false);
    }
  };

  return (
    <Group
      title="本地模型与推理服务"
      aside={
        <div className="flex items-center gap-3 text-[11.5px] font-normal">
          <button
            type="button"
            disabled={loading}
            onClick={() => void inspect()}
            className="text-[var(--accent)] hover:underline cursor-pointer disabled:opacity-50"
          >
            {loading ? "检测中…" : hw ? "重新检测" : "检测硬件与目录"}
          </button>
          <button
            type="button"
            disabled={probing}
            onClick={() => void probe()}
            className="text-[var(--text-secondary)] hover:text-[var(--text-primary)] cursor-pointer disabled:opacity-50"
          >
            {probing ? "探测中…" : "探测本地服务"}
          </button>
        </div>
      }
    >
      {hw ? (
        <Row
          title="本机配置"
          desc={[
            `${hw.total_ram_gb.toFixed(1)} GB 内存`,
            `${hw.cpu_cores} 核`,
            hw.gpu_name,
            hw.vram_gb != null ? `${hw.vram_gb.toFixed(1)} GB 显存` : null,
          ]
            .filter(Boolean)
            .join(" · ")}
        >
          <span className="text-[11px] font-mono-num text-[var(--text-muted)]">已识别</span>
        </Row>
      ) : (
        <div className="ui-block">
          <span className="ui-label">
            支持统一管理语音与视觉 / 操控本地模型，并可一键探测本机 Ollama、llama.cpp 与 vLLM 服务。
          </span>
        </div>
      )}

      {models.map((m) => (
        <Row
          key={m.id}
          title={m.name}
          desc={[
            KIND_LABEL[m.kind],
            `${m.size_mb >= 1024 ? `${(m.size_mb / 1024).toFixed(1)} GB` : `${Math.round(m.size_mb)} MB`}`,
            `最低 ${m.min_ram_gb} GB 内存${m.min_vram_gb > 0 ? ` / ${m.min_vram_gb} GB 显存` : ""}`,
          ].join(" · ")}
        >
          <span className="text-[11px] text-[var(--text-muted)]">{m.recommendation}</span>
        </Row>
      ))}

      {probes.map((p) => (
        <Row
          key={p.base_url}
          title={`${p.service} · ${p.online ? `在线 (${p.latency_ms} ms)` : "未运行"}`}
          desc={
            p.online && p.models.length > 0
              ? `${p.base_url} · 模型：${p.models.slice(0, 4).join("、")}${p.models.length > 4 ? "…" : ""}`
              : p.base_url
          }
        >
          <span className={`text-[11px] ${p.online ? "text-[var(--accent)]" : "text-[var(--text-muted)]"}`}>
            {p.online ? "可用" : "离线"}
          </span>
        </Row>
      ))}

      {note && (
        <div className="ui-block !pt-1">
          <span className="ui-label">{note}</span>
        </div>
      )}
    </Group>
  );
}
