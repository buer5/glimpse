import { useState } from "react";
import type { ControlRunSnapshot } from "../shared/types";
import { SkydiveBarCanvas, SkydiveCloudMascot } from "./SkydiveBarApp";

type DemoPreset = "idle" | "listening" | "running" | "approval";

function makeSnapshot(preset: DemoPreset): ControlRunSnapshot {
  const base: ControlRunSnapshot = {
    run_id: "demo-run",
    goal: "打开设置并检查网络状态",
    dry_run: false,
    safety_tier: "guarded_auto",
    active_router_tier: "hybrid",
    voice_listening: false,
    fallback_notice: null,
    status: "idle",
    step: 0,
    cost_usd: 0,
    message: "",
    pending_approval: null,
    history: [],
  };
  if (preset === "listening") {
    return { ...base, voice_listening: true };
  }
  if (preset === "running") {
    return { ...base, status: "running", step: 2 };
  }
  if (preset === "approval") {
    return {
      ...base,
      status: "waiting_approval",
      step: 3,
      pending_approval: {
        action: "点击「确认删除临时缓存」",
        reason: "高危操作确认",
      },
    };
  }
  return base;
}

export function SkydiveDemo() {
  const [preset, setPreset] = useState<DemoPreset>("listening");
  const [goalInput, setGoalInput] = useState("");
  const [bgLight, setBgLight] = useState(false);

  const snap = makeSnapshot(preset);

  return (
    <div
      className={`h-full w-full overflow-y-auto px-6 py-8 flex flex-col items-center gap-8 ${
        bgLight ? "bg-[#F3F4F6] text-[#111827]" : "bg-[#1B1C1C] text-[#EAEAEA]"
      }`}
    >
      <div className="w-full max-w-[780px] flex items-center justify-between gap-4 border-b border-white/10 pb-4">
        <div>
          <h1 className="text-[16px] font-semibold tracking-tight">Skydive 交互与图标 Web Demo</h1>
          <p className="text-[12px] opacity-65 mt-0.5">与桌面端 SkydiveBarApp 共用同一套 SVG 与胶囊组件</p>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setBgLight((v) => !v)}
            className="h-8 px-3 rounded-[8px] border border-white/15 bg-white/5 hover:bg-white/10 text-[12px] cursor-pointer"
          >
            {bgLight ? "切深色背景" : "切浅色背景"}
          </button>
        </div>
      </div>

      {/* Interactive live sandbox */}
      <section className="w-full max-w-[780px] rounded-[12px] border border-white/10 bg-black/20 p-6 flex flex-col items-center gap-5">
        <div className="flex flex-wrap items-center justify-center gap-2">
          {(
            [
              ["idle", "1. 待命（Control computer）"],
              ["listening", "2. 语音监听（Listening + 图标）"],
              ["running", "3. 运行中（Talk or type）"],
              ["approval", "4. 高危确认（Confirm Pill）"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              onClick={() => setPreset(id)}
              className={`h-8 px-3 rounded-full text-[12px] cursor-pointer transition-colors ${
                preset === id
                  ? "bg-[#2563EB] text-white font-medium"
                  : "border border-white/12 bg-white/5 hover:bg-white/10 opacity-80"
              }`}
            >
              {label}
            </button>
          ))}
        </div>

        <div className="w-full min-h-[150px] rounded-[10px] border border-dashed border-white/15 flex items-center justify-center p-6">
          <SkydiveBarCanvas
            snap={snap}
            goalInput={goalInput}
            onGoalInputChange={setGoalInput}
            onSubmit={() => setPreset("running")}
            onToggleVoice={() => setPreset((p) => (p === "listening" ? "idle" : "listening"))}
            onStop={() => setPreset("idle")}
            onClose={() => setPreset("idle")}
            onApproval={(ok) => setPreset(ok ? "running" : "idle")}
          />
        </div>
      </section>

      {/* Side-by-side 3 states + icon zoom */}
      <section className="w-full max-w-[780px] grid grid-cols-1 md:grid-cols-2 gap-4">
        <div className="rounded-[12px] border border-white/10 bg-black/20 p-5 flex flex-col items-center gap-3">
          <span className="text-[11.5px] opacity-65 self-start">图标放大对比（1x / 2x）</span>
          <div className="flex items-center gap-8 py-4">
            <SkydiveCloudMascot className="w-12 h-12" />
            <SkydiveCloudMascot className="w-24 h-24" />
          </div>
        </div>

        <div className="rounded-[12px] border border-white/10 bg-black/20 p-5 flex flex-col items-center justify-center gap-5">
          <span className="text-[11.5px] opacity-65 self-start">三态静态对照</span>
          <SkydiveBarCanvas
            snap={makeSnapshot("idle")}
            goalInput=""
            onGoalInputChange={() => {}}
            onSubmit={() => {}}
            onToggleVoice={() => setPreset("listening")}
            onStop={() => {}}
            onClose={() => {}}
            onApproval={() => {}}
          />
          <SkydiveBarCanvas
            snap={makeSnapshot("running")}
            goalInput=""
            onGoalInputChange={() => {}}
            onSubmit={() => {}}
            onToggleVoice={() => {}}
            onStop={() => setPreset("idle")}
            onClose={() => {}}
            onApproval={() => {}}
          />
        </div>
      </section>
    </div>
  );
}
