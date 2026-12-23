import { useEffect, useState } from "react";
import { formatWhen } from "../../shared/format";
import { api } from "../../shared/ipc";
import type { ScanDecision } from "../../shared/types";
import { Choice } from "../../shared/menu";
import { Group, NumberField, Panel, Row, TextField, Toggle } from "./fields";
import type { Config } from "./stored";

const CHAT_RATES = [
  { id: "0", label: "不闲聊" },
  { id: "1", label: "1 次" },
  { id: "2", label: "2 次" },
  { id: "4", label: "4 次" },
] as const;

/** Matches `HISTORY_RETENTION_CHOICES` in storage/config.rs; 0 keeps every conversation. */
const RETENTION = [
  { id: "3", label: "3 天" },
  { id: "7", label: "7 天" },
  { id: "30", label: "30 天" },
  { id: "90", label: "90 天" },
  { id: "0", label: "一直留着" },
] as const;
type Days = (typeof RETENTION)[number]["id"];

const DECISION: Record<ScanDecision["decision"], string> = {
  tip: "提醒了你",
  chat: "聊了一句",
  silent: "没什么要说",
  held: "忍住没说",
  privacy: "隐私内容，没看",
  error: "出错",
};
const FEW = 6;

/** What came of the last looks at the screen. */
function RecentLooks() {
  const [looks, setLooks] = useState<ScanDecision[] | null>(null);
  const [all, setAll] = useState(false);
  useEffect(() => {
    api.scanDecisions(30).then(setLooks).catch(() => {});
  }, []);
  if (!looks) return null;
  const last = looks[0];
  return (
    <Group title="最近看过的" value={last ? `${last.app} · ${DECISION[last.decision]} · ${formatWhen(last.ts)}` : "还没有看过屏幕"}>
      {looks.length === 0 && <Row title={<span className="text-[var(--text-muted)]">还没有看过屏幕</span>} />}
      {(all ? looks : looks.slice(0, FEW)).map((s) => (
        <Row key={`${s.ts}-${s.app}`} title={s.app} state={s.note || s.title}>
          <span className={`text-ui ${s.decision === "error" ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
            {DECISION[s.decision]} · {formatWhen(s.ts)}
          </span>
        </Row>
      ))}
      {looks.length > FEW && !all && (
        <button type="button" onClick={() => setAll(true)} className="ui-link block px-row py-2.5 text-ui">
          看全部 {looks.length} 条
        </button>
      )}
    </Group>
  );
}

/** Shortening it deletes conversations at once, so that asks first. */
function Retention({ config: { cfg, update } }: { config: Config }) {
  const [asked, setAsked] = useState<Days | null>(null);
  const now = String(cfg.history_retention_days) as Days;
  const choose = (days: Days) => {
    const shorter = Number(days) > 0 && (now === "0" || Number(days) < Number(now));
    if (shorter) setAsked(days);
    else if (days !== now) void update({ history_retention_days: Number(days) });
  };
  return (
    <>
      <Row title="对话保留多久" desc="这么久没动过就删掉，固定的一直留着">
        <Choice label="对话保留多久" value={asked ?? now} options={RETENTION} onChange={choose} />
      </Row>
      {asked && (
        <div role="alertdialog" aria-label="确认缩短保留时间" className="ui-block flex items-center gap-1.5">
          <p className="flex-1 text-[var(--danger)]">{asked} 天没动过的对话会马上删除，不能恢复</p>
          <button type="button" onClick={() => setAsked(null)} className="ui-btn">
            取消
          </button>
          <button
            type="button"
            data-tone="danger"
            onClick={() => {
              setAsked(null);
              void update({ history_retention_days: Number(asked) });
            }}
            className="ui-btn"
          >
            确认删除
          </button>
        </div>
      )}
    </>
  );
}

const listOf = (text: string) =>
  text
    .split(/[,，]/)
    .map((s) => s.trim())
    .filter(Boolean);

export function PrivacySection({ config }: { config: Config }) {
  const { cfg, update } = config;
  const [programs, words] = [cfg.blacklist_processes, cfg.blacklist_keywords];
  return (
    <>
      <Panel>
        <Row title="停下多久后看一眼屏幕" desc="键盘和鼠标都不动的时间">
          <NumberField label="停下多久后看一眼" min={2} max={30} value={cfg.pause_trigger_secs} onCommit={(n) => void update({ pause_trigger_secs: Math.round(n) })} unit="秒" />
        </Row>
        <Row title="两次提醒至少隔多久">
          <NumberField
            label="两次提醒至少隔多久"
            min={5}
            max={300}
            step={5}
            value={cfg.proactive_cooldown_secs}
            onCommit={(n) => void update({ proactive_cooldown_secs: Math.round(n) })}
            unit="秒"
          />
        </Row>
        <Row title="每小时最多闲聊" desc="画面平静时随口聊一句">
          <Choice label="每小时最多闲聊" value={String(cfg.chat_per_hour) as "0"} options={CHAT_RATES} onChange={(n) => void update({ chat_per_hour: Number(n) })} />
        </Row>
        <Toggle
          label="留意其他桌面"
          desc="别的虚拟桌面上构建结束、报错或在等你时提醒，不会切换桌面"
          checked={cfg.scan_other_desktops}
          onChange={(scan_other_desktops) => void update({ scan_other_desktops })}
        />
        <Toggle
          label="省流量"
          desc="编辑器、终端和文档只读文字，其他窗口的截图缩小后再发"
          checked={cfg.scan_saver}
          onChange={(scan_saver) => void update({ scan_saver })}
        />
        <Toggle
          label="用电池时省电"
          desc="间隔拉长到三倍，电量低于 20% 时暂停"
          checked={cfg.battery_saver}
          onChange={(battery_saver) => void update({ battery_saver })}
        />
      </Panel>

      <Panel>
        <Group title="不看这些窗口" value={[programs.length > 0 && `${programs.length} 个程序`, words.length > 0 && `标题里有 ${words.length} 个词之一的`].filter(Boolean).join("，") || "都看"}>
          <Row title="程序" desc="用逗号分开">
            <TextField
              label="不看的程序"
              code
              value={programs.join(", ")}
              placeholder="KeePass.exe, WeChat.exe"
              onCommit={(text) => void update({ blacklist_processes: listOf(text) })}
              className="!w-[460px]"
            />
          </Row>
          <Row title="标题里有这些字" desc="用逗号分开">
            <TextField
              label="标题里有这些字就不看"
              value={words.join(", ")}
              placeholder="银行, 密码"
              onCommit={(text) => void update({ blacklist_keywords: listOf(text) })}
              className="!w-[380px]"
            />
          </Row>
        </Group>

        <Group title="记忆和保留" value={`对话${cfg.history_retention_days === 0 ? "一直留着" : `留 ${cfg.history_retention_days} 天`}${cfg.auto_memory_extract ? "，自动整理记忆" : ""}`}>
          <Toggle
            label="自动整理记忆"
            desc="从对话和窗口标题里记下习惯与进行中的事，不用截图"
            checked={cfg.auto_memory_extract}
            onChange={(auto_memory_extract) => void update({ auto_memory_extract })}
          />
          <Toggle
            label="截图和录屏里看不到 Glimpse"
            checked={cfg.exclude_from_capture}
            onChange={(exclude_from_capture) => void update({ exclude_from_capture })}
          />
          <Retention config={config} />
        </Group>

        <RecentLooks />
      </Panel>
    </>
  );
}
