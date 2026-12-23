import { CloseIcon } from "../shared/icons";
import { IconButton } from "../shared/ui";
import { Heading, Row } from "./settings/fields";
import type { SettingsSection } from "./settings/sections";
import { useConfig, useVoice } from "./settings/stored";
import { Dialog } from "./shell/Dialog";
import { PanelHead } from "../shared/panels";

export const ONBOARDING_KEY = "glimpse.onboarding.done";

/** Shown on the first start and from Ctrl+K: the model to connect, what stays unseen, and the keys to know. */
export function OnboardingOverlay({ onClose, onOpenSettings }: { onClose: () => void; onOpenSettings: (section: SettingsSection) => void }) {
  const { cfg } = useConfig();
  const { voice } = useVoice();
  const finish = () => {
    window.localStorage.setItem(ONBOARDING_KEY, "1");
    onClose();
  };
  const goTo = (section: SettingsSection) => {
    finish();
    onOpenSettings(section);
  };
  if (!cfg) return null;
  const keys = [
    { does: "打开或收起 Glimpse", keys: cfg.hotkey_summon },
    { does: "按住说话", keys: voice?.config.ptt_hotkey },
    { does: "搜索和命令", keys: "Ctrl+K" },
  ].filter((k) => k.keys);

  return (
    <Dialog label="使用引导" width={560} onClose={finish}>
      <PanelHead title="开始用 Glimpse">
        <IconButton label="关闭" onClick={finish}>
          <CloseIcon />
        </IconButton>
      </PanelHead>
      <div className="ui-panel-rows !pt-0">
        <Row title="接上模型" state={cfg.has_api_key ? `正在用 ${cfg.deep_model}` : "填一个 API Key，或者用本机的 Ollama"}>
          <button type="button" onClick={() => goTo("model")} className={cfg.has_api_key ? "ui-btn" : "ui-btn-primary"}>
            {cfg.has_api_key ? "换一个" : "去设置"}
          </button>
        </Row>
        <Row title="你停下来时看一眼屏幕" state="微信、QQ 和密码管理器不看">
          <button type="button" onClick={() => goTo("privacy")} className="ui-btn">
            改名单
          </button>
        </Row>
        <div className="mt-2 flex items-end justify-between pr-row">
          <Heading>快捷键</Heading>
          <button type="button" onClick={() => goTo("shortcuts")} className="ui-link pb-1 text-ui">
            全部
          </button>
        </div>
        {keys.map((k) => (
          <Row key={k.does} title={k.does}>
            <span className="font-code text-ui text-[var(--text-secondary)]">{k.keys}</span>
          </Row>
        ))}
      </div>
    </Dialog>
  );
}
