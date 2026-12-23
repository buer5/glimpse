import type { ComponentType } from "react";
import type { LucideProps } from "lucide-react";
import { AutoModeIcon, DefaultModeIcon, PlanModeIcon, ReadOnlyModeIcon, TurboModeIcon } from "../icons";
import type { AgentMode, ThinkingLevel } from "../types";

/** What the agent may do without asking, from the most careful to the freest. */
export const AGENT_MODES: {
  v: AgentMode;
  label: string;
  desc: string;
  color: string;
  Icon: ComponentType<LucideProps>;
}[] = [
  { v: "Plan", label: "Plan", desc: "先调研出计划，每一步修改都问你", color: "#8b5cf6", Icon: PlanModeIcon },
  { v: "ReadOnly", label: "只读", desc: "只读取和查找，修改留给你来做", color: "#64748b", Icon: ReadOnlyModeIcon },
  { v: "Default", label: "默认", desc: "读取直接执行，修改和命令先问你", color: "#2563eb", Icon: DefaultModeIcon },
  { v: "Auto", label: "Auto", desc: "工作区内直接执行，危险命令先问你", color: "#10b981", Icon: AutoModeIcon },
  { v: "Turbo", label: "Turbo", desc: "所有操作直接执行", color: "#f97316", Icon: TurboModeIcon },
];

/** How long the model thinks before it answers; `null` leaves it to the model's own setting. */
export const THINKING: { v: ThinkingLevel | null; label: string; desc: string }[] = [
  { v: null, label: "默认", desc: "按模型自己的设置" },
  { v: "low", label: "低", desc: "少想一点，回得快" },
  { v: "medium", label: "中", desc: "速度和深度平衡" },
  { v: "high", label: "高", desc: "想得最深，适合难题" },
];
