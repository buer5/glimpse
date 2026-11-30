import type { AgentMode } from "./types";

export interface AgentScopeRule {
  label: string;
  shortAuto: string;
  shortGate: string;
  autoAllow: string;
  gated: string;
  antiWaste: string;
}

export const AGENT_SCOPE_SPEC: Record<AgentMode, AgentScopeRule> = {
  Plan: {
    label: "Plan",
    shortAuto: "只读与联网免批",
    shortGate: "一切写操作与命令需逐条审批",
    autoAllow: "Read / List / Glob / Search / WebSearch / WebFetch / Info / Task / Todo",
    gated: "一切 Edit / Write / Command 逐条弹窗审批",
    antiWaste: "调查阶段一律用只读工具，严禁用 Command 跑 dir/cat/rg/curl 触发无谓审批；未输出完整编号计划前不发起写调用。",
  },
  ReadOnly: {
    label: "只读",
    shortAuto: "仅读取、搜索与联网",
    shortGate: "写操作与命令直接拒绝",
    autoAllow: "全部只读、联网检索与 Task 子代理工具",
    gated: "Edit / Write / Command 系统直接硬拒绝（Deny）",
    antiWaste: "严禁输出任何 Edit / Write / Command 工具块白白浪费一轮上下文；查清后直接 Finish 给出文件路径、行号与代码修改方案。",
  },
  Default: {
    label: "默认",
    shortAuto: "读取与联网直接执行",
    shortGate: "每次修改和命令先问你",
    autoAllow: "全部只读与联网工具免批直行",
    gated: "每次 Edit / Write / Command 均需用户点击同意",
    antiWaste: "凡能用 Read / Search / Glob / List / WebFetch / WebSearch 完成的查看动作，严禁调用 Command 打断用户；同一文件多处修改尽量合并为单次 Edit。",
  },
  Auto: {
    label: "Auto",
    shortAuto: "工作区内读写与安全命令直行",
    shortGate: "越界写入与高危命令先问你",
    autoAllow: "全部读类 + 工作区内 Edit/Write + 安全审查通过的构建/测试/查询命令",
    gated: "工作区外写文件，以及删除、改写 Git 历史、全局安装、改环境变量、下载即执行命令",
    antiWaste: "临时文件与产出物一律放在工作区内，优先用无副作用命令验证，避免越界触发审批阻塞循环。",
  },
  Turbo: {
    label: "Turbo",
    shortAuto: "工作区内外全操作直行",
    shortGate: "无拦截，由 Agent 自守红线",
    autoAllow: "工作区内外全部读写与命令零审批直行",
    gated: "无系统拦截（由 Agent 自行守住破坏性红线）",
    antiWaste: "用户已授权的任务直接动手修改、验证并 Finish，不要反问“要不要我帮你改”空耗轮次；仅对未明确要求的不可逆删除/强推停下确认。",
  },
};

export function buildAgentScopePrompt(mode: AgentMode): string {
  const s = AGENT_SCOPE_SPEC[mode];
  return [
    `<permission_scope mode="${mode}">`,
    `- 免批直行：${s.autoAllow}`,
    `- 拦截/审批边界：${s.gated}`,
    `- 防浪费铁律：${s.antiWaste}`,
    `</permission_scope>`,
  ].join("\n");
}
