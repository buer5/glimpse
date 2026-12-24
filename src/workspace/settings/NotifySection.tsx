import { useCallback, useEffect, useState } from "react";
import { api } from "../../shared/ipc";
import { Choice } from "../../shared/menu";
import type { NotifyRule, NotifyTopic, NotifyWay } from "../../shared/types";
import { Note, NumberField, Panel, Row, Toggle, type Preset } from "./fields";
import { useNotify, type Config } from "./stored";

const TOPICS: readonly { id: NotifyTopic; label: string; desc: string }[] = [
  { id: "ask", label: "等我同意或回答", desc: "不管选哪种，小球旁都会一直提示到你处理" },
  { id: "chat", label: "对话", desc: "一条回答写完了" },
  { id: "agent", label: "Agent", desc: "一次任务做完或中断了" },
  { id: "bots", label: "Bots", desc: "一个 Bot 做完了你派的活" },
  { id: "team", label: "Team", desc: "总管写好了交付说明" },
  { id: "group", label: "群聊", desc: "这一轮大家都说完了" },
  { id: "routine", label: "例行任务", desc: "有了新结果，或者没做成" },
  { id: "reminder", label: "提醒和日程", desc: "到时间了，专注计时结束也算" },
];

const WAYS: readonly { id: NotifyWay; label: string }[] = [
  { id: "system", label: "系统通知" },
  { id: "orb", label: "小球提示" },
  { id: "both", label: "两种都要" },
  { id: "off", label: "不通知" },
];

const WHENS: readonly { id: NotifyRule["when"]; label: string; hint?: string }[] = [
  { id: "away", label: "没在用 Glimpse 时", hint: "前台是别的程序" },
  { id: "always", label: "总是" },
];

const SHORTEST: readonly Preset[] = [
  { value: 0, label: "都通知" },
  { value: 10, label: "10 秒" },
  { value: 30, label: "30 秒" },
  { value: 60, label: "1 分钟" },
  { value: 300, label: "5 分钟" },
];

/** What Glimpse tells you, how, and when. */
export function NotifySection({ config: { cfg, update: updateConfig } }: { config: Config }) {
  const { value: notify, error, update } = useNotify();
  const [blocked, setBlocked] = useState<string | null>(null);
  const [tried, setTried] = useState<{ text: string; failed: boolean } | null>(null);
  const look = useCallback(() => void api.notificationsBlocked().then(setBlocked).catch((e) => setBlocked(String(e))), []);
  useEffect(() => {
    look();
    // Back from Windows' own settings.
    window.addEventListener("focus", look);
    return () => window.removeEventListener("focus", look);
  }, [look]);
  if (!notify) return error ? <Note>{error}</Note> : null;
  const set = (id: NotifyTopic, patch: Partial<NotifyRule>) => void update((now) => ({ ...now, [id]: { ...now[id], ...patch } }));

  return (
    <>
      {error && <Note>{error}</Note>}
      <Panel>
        {TOPICS.map(({ id, label, desc }) => (
          <Row key={id} title={label} desc={desc}>
            {notify[id].way !== "off" && (
              <Choice label={`${label}，什么时候通知`} value={notify[id].when} options={WHENS} onChange={(when) => set(id, { when })} />
            )}
            <Choice label={`${label}，怎么通知`} value={notify[id].way} options={WAYS} onChange={(way) => set(id, { way })} />
          </Row>
        ))}
      </Panel>
      <Panel>
        <Row title="至少做了多久才通知" desc="对话、Agent、Bots 和群聊">
          <NumberField
            label="至少做了多久才通知"
            min={0}
            max={3600}
            step={10}
            value={notify.min_secs}
            onCommit={(n) => void update((now) => ({ ...now, min_secs: Math.round(n) }))}
            unit="秒"
            none="都通知"
            presets={SHORTEST}
          />
        </Row>
        <Toggle label="提示音" checked={cfg.sound_enabled} onChange={(sound_enabled) => void updateConfig({ sound_enabled })} />
        <Row
          title="Windows 通知"
          state={blocked ?? tried?.text}
          tone={blocked || tried?.failed ? "danger" : "muted"}
        >
          <button type="button" onClick={() => void api.openNotificationSettings().catch((e) => setTried({ text: String(e), failed: true }))} className="ui-link text-ui">
            Windows 设置
          </button>
          <button
            type="button"
            onClick={() =>
              void api
                .tryNotification()
                .then(() => setTried({ text: "发出了，没看到就看看 Windows 是不是开了勿扰", failed: false }))
                .catch((e) => setTried({ text: String(e), failed: true }))
            }
            className="ui-btn"
          >
            发一条试试
          </button>
        </Row>
      </Panel>
    </>
  );
}
