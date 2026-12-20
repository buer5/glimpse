import { useEffect, useState } from "react";
import { CustomSelect } from "../../shared/CustomSelect";
import { TrashIcon } from "../../shared/icons";
import { api } from "../../shared/ipc";
import type {
  SelectionMenuConfig,
  SelectionModifier,
  SelectionTranslatePriority,
  SelectionTriggerMode,
  TranslateEngineCheck,
} from "../../shared/types";
import { FluentToggle, Group, Row } from "./settingsUi";

const TRIGGER_OPTIONS: { value: SelectionTriggerMode; label: string }[] = [
  { value: "direct", label: "直接划词" },
  { value: "modifier", label: "按住修饰键划词" },
];

const MODIFIER_OPTIONS: { value: SelectionModifier; label: string }[] = [
  { value: "alt", label: "Alt" },
  { value: "ctrl", label: "Ctrl" },
  { value: "shift", label: "Shift" },
];

const LANG_OPTIONS = [
  { value: "auto", label: "中英智能互译（自动识别）" },
  { value: "zh-CN", label: "始终译为简体中文" },
  { value: "en", label: "始终译为 English" },
  { value: "ja", label: "始终译为日本語" },
  { value: "ko", label: "始终译为한국어" },
];

const PRIORITY_OPTIONS: { value: SelectionTranslatePriority; label: string }[] = [
  { value: "google_first", label: "Google 优先 · 失败自动回退 Microsoft" },
  { value: "microsoft_first", label: "Microsoft 优先 · 失败自动回退 Google" },
];

export function SelectionMenuSettings() {
  const [cfg, setCfg] = useState<SelectionMenuConfig | null>(null);
  const [newProc, setNewProc] = useState("");
  const [checking, setChecking] = useState(false);
  const [checkResult, setCheckResult] = useState<TranslateEngineCheck | null>(null);
  const [status, setStatus] = useState("");

  useEffect(() => {
    api.getSelectionMenuConfig().then(setCfg).catch(() => {});
  }, []);

  const persist = async (next: SelectionMenuConfig, note?: string) => {
    setCfg(next);
    try {
      const saved = await api.saveSelectionMenuConfig(next);
      setCfg(saved);
      if (note) {
        setStatus(note);
        window.setTimeout(() => setStatus(""), 2000);
      }
    } catch (e) {
      setStatus(String(e));
    }
  };

  const handleTest = async () => {
    setChecking(true);
    setCheckResult(null);
    try {
      const res = await api.testSelectionTranslateEngines();
      setCheckResult(res);
    } finally {
      setChecking(false);
    }
  };

  const addBlacklist = (e: React.FormEvent) => {
    e.preventDefault();
    if (!cfg) return;
    const item = newProc.trim();
    if (!item) return;
    if (cfg.process_blacklist.some((x) => x.toLowerCase() === item.toLowerCase())) {
      setNewProc("");
      return;
    }
    setNewProc("");
    void persist(
      { ...cfg, process_blacklist: [...cfg.process_blacklist, item] },
      `已加入黑名单：${item}`,
    );
  };

  const removeBlacklist = (item: string) => {
    if (!cfg) return;
    void persist(
      { ...cfg, process_blacklist: cfg.process_blacklist.filter((x) => x !== item) },
      `已移除：${item}`,
    );
  };

  if (!cfg) return null;

  return (
    <div className="space-y-5">
      <Group
        title="全局鼠标划词菜单"
        aside={status ? <span className="text-[11px] text-[var(--accent)]">{status}</span> : undefined}
      >
        <FluentToggle
          label="启用全局划词菜单"
          desc="在任意应用中鼠标拖拽或双击选词后，于指针旁显示「翻译 / 解释」无焦点浮窗"
          checked={cfg.enabled}
          onChange={(enabled) => void persist({ ...cfg, enabled }, enabled ? "已开启划词菜单" : "已关闭划词菜单")}
        />
        <Row title="触发方式" desc="直接划词会在鼠标抬起时弹出；修饰键模式仅在按住指定键划词时弹出">
          <CustomSelect
            ariaLabel="划词触发方式"
            value={cfg.trigger_mode}
            options={TRIGGER_OPTIONS}
            onChange={(trigger_mode) =>
              void persist({ ...cfg, trigger_mode: trigger_mode as SelectionTriggerMode }, "触发方式已更新")
            }
            className="!w-[168px]"
          />
        </Row>
        {cfg.trigger_mode === "modifier" && (
          <Row title="划词修饰键" desc="配合鼠标拖拽或双击选词按住的键">
            <div className="ui-seg">
              {MODIFIER_OPTIONS.map((m) => (
                <button
                  key={m.value}
                  type="button"
                  data-active={cfg.modifier === m.value}
                  onClick={() => void persist({ ...cfg, modifier: m.value }, `修饰键已设为 ${m.label}`)}
                >
                  {m.label}
                </button>
              ))}
            </div>
          </Row>
        )}
      </Group>

      <Group title="翻译引擎与语言策略">
        <Row title="默认目标语言" desc="中英智能互译会在纯中文时自动译为英文，其余情况译为简体中文">
          <CustomSelect
            ariaLabel="默认目标语言"
            value={cfg.default_target_lang}
            options={LANG_OPTIONS}
            onChange={(default_target_lang) =>
              void persist({ ...cfg, default_target_lang }, "默认目标语言已保存")
            }
            className="!w-[216px]"
          />
        </Row>
        <Row title="引擎优先级与自动回退" desc="主引擎不可用或超时（3.8 秒）时自动切换备用引擎，AI 翻译与解释调用轻量档模型并记入账本">
          <CustomSelect
            ariaLabel="翻译引擎优先级"
            value={cfg.engine_priority}
            options={PRIORITY_OPTIONS}
            onChange={(engine_priority) =>
              void persist({ ...cfg, engine_priority: engine_priority as SelectionTranslatePriority }, "翻译引擎顺序已保存")
            }
            className="!w-[258px]"
          />
        </Row>
        <Row title="引擎连通性测试" desc="实时检测 Google 翻译与 Microsoft 翻译当前网络可达性">
          <button
            type="button"
            disabled={checking}
            onClick={() => void handleTest()}
            className="px-3 py-1.5 rounded-[7px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-subtle)] text-[11.5px] text-[var(--text-primary)] cursor-pointer disabled:opacity-45"
          >
            {checking ? "检测中…" : "测试翻译引擎"}
          </button>
        </Row>
        {checkResult && (
          <div className="px-4 py-2.5 border-t border-[var(--border-hairline)] grid grid-cols-1 md:grid-cols-2 gap-2 text-[11.5px]">
            <div className="rounded-[7px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 py-2">
              <span className="font-medium">Google 翻译：</span>
              <span className={checkResult.google_ok ? "text-[var(--accent)]" : "text-[var(--danger)]"}>
                {checkResult.google_detail}
              </span>
            </div>
            <div className="rounded-[7px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 py-2">
              <span className="font-medium">Microsoft 翻译：</span>
              <span className={checkResult.microsoft_ok ? "text-[var(--accent)]" : "text-[var(--danger)]"}>
                {checkResult.microsoft_detail}
              </span>
            </div>
          </div>
        )}
      </Group>

      <Group title="隐私与防打扰">
        <FluentToggle
          label="全屏游戏 / 独占视频自动静默"
          desc="检测到全屏游戏、全屏视频或屏幕录制共享时自动禁止弹出划词工具条；Glimpse 自身窗口默认始终跳过"
          checked={cfg.fullscreen_silent}
          onChange={(fullscreen_silent) =>
            void persist({ ...cfg, fullscreen_silent }, fullscreen_silent ? "已启用全屏静默" : "已关闭全屏静默")
          }
        />
        <div className="px-4 py-3 border-t border-[var(--border-hairline)] space-y-2.5">
          <div>
            <div className="text-[12px] font-medium text-[var(--text-primary)]">应用进程黑名单</div>
            <div className="text-[11px] text-[var(--text-muted)]">
              下列应用内划词不会弹出菜单（可添加终端、IDE 如 windowsterminal.exe、Code.exe 或密码管理器进程名）
            </div>
          </div>
          <div className="flex flex-wrap gap-1.5">
            {cfg.process_blacklist.map((proc) => (
              <span
                key={proc}
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-[6px] border border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[11px] font-mono-num text-[var(--text-primary)]"
              >
                <span>{proc}</span>
                <button
                  type="button"
                  title={`从黑名单移除 ${proc}`}
                  onClick={() => removeBlacklist(proc)}
                  className="text-[var(--text-muted)] hover:text-[var(--danger)] cursor-pointer"
                >
                  <TrashIcon className="w-3 h-3" />
                </button>
              </span>
            ))}
          </div>
          <form onSubmit={addBlacklist} className="flex items-center gap-2 pt-1">
            <input
              aria-label="添加黑名单进程名"
              value={newProc}
              onChange={(e) => setNewProc(e.target.value)}
              placeholder="输入进程名，如 windowsterminal.exe 或 Code.exe"
              className="ui-input flex-1 min-w-0"
            />
            <button
              type="submit"
              disabled={!newProc.trim()}
              className="ui-btn-primary shrink-0 disabled:opacity-45"
            >
              添加
            </button>
          </form>
        </div>
      </Group>
    </div>
  );
}
