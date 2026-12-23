import type { AppMode, StateSnapshot } from "../shared/types";

export const MODE_LABEL: Record<AppMode, string> = {
  NormalScan: "正常扫描",
  ManualOnly: "仅手动召唤",
  PrivacyClosed: "彻底闭眼",
};

export const MODE_HINT: Record<AppMode, string> = {
  NormalScan: "隔一会儿看一眼屏幕",
  ManualOnly: "叫它才看",
  PrivacyClosed: "完全不看",
};

export const MODES: readonly AppMode[] = ["NormalScan", "ManualOnly", "PrivacyClosed"];

/** Why Glimpse does not look at the screen, or keeps quiet, right now; `null` while all is as usual. A stretch of focus
 *  goes without saying where its clock `runs`. */
export function holdingBack(snap: StateSnapshot, runs: boolean): string | null {
  if (snap.mode === "PrivacyClosed") return MODE_LABEL.PrivacyClosed;
  if (!runs && snap.focus_until && snap.focus_until * 1000 > Date.now()) return "专注免打扰";
  if (snap.auto_stealth_reason) return "录屏隐身";
  if (snap.game_suppressed) return "游戏抑制";
  if (snap.video_dimmed) return "视频低扰";
  if (snap.auto_privacy_closed) return "隐私闭眼";
  return null;
}
