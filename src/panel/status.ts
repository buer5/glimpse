import type { AppMode, StateSnapshot } from "../shared/types";

export const MODE_LABEL: Record<AppMode, string> = {
  NormalScan: "正常扫描",
  ManualOnly: "仅手动召唤",
  PrivacyClosed: "彻底闭眼",
};

export const NEXT_MODE: Record<AppMode, AppMode> = {
  NormalScan: "ManualOnly",
  ManualOnly: "PrivacyClosed",
  PrivacyClosed: "NormalScan",
};

export function perceptionLabel(snap: StateSnapshot): string {
  if (snap.focus_until && snap.focus_until * 1000 > Date.now()) return "专注免打扰";
  if (snap.auto_stealth_reason) return "录屏隐身";
  if (snap.game_suppressed) return "游戏抑制";
  if (snap.video_dimmed) return "视频低扰";
  if (snap.auto_privacy_closed) return "隐私闭眼";
  return "正常感知";
}
