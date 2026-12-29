import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../shared/ipc";
import type { ConfigView, SaveConfigInput, UseApiConfigView, VoiceConfigPayload, VoiceStatusView } from "../../shared/types";

/** Settings that are saved the moment they change: each change is applied to what is stored by then, one after the
 *  other, so two quick ones, or one made in another window, never undo each other. */
function useStored<View, Input extends View = View>(read: () => Promise<View>, write: (next: Input) => Promise<View>) {
  const [value, setValue] = useState<View | null>(null);
  const [error, setError] = useState("");
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const waiting = useRef(0);
  const io = useRef({ read, write });
  io.current = { read, write };

  const load = useCallback(() => {
    queue.current = queue.current
      .then(() => io.current.read())
      .then((v) => {
        if (waiting.current === 0) setValue(v);
      })
      .catch((e) => setError(String(e)));
  }, []);
  useEffect(() => {
    load();
    window.addEventListener("focus", load);
    return () => window.removeEventListener("focus", load);
  }, [load]);

  /** False if the change was refused; `error` says why. */
  const update = useCallback((change: (now: View) => Input): Promise<boolean> => {
    waiting.current += 1;
    setValue((v) => v && change(v));
    const settle = (v: View) => {
      waiting.current -= 1;
      if (waiting.current === 0) setValue(v);
    };
    const work = queue.current.then(async () => {
      try {
        settle(await io.current.write(change(await io.current.read())));
        setError("");
        return true;
      } catch (e) {
        setError(String(e));
        settle(await io.current.read());
        return false;
      }
    });
    queue.current = work;
    return work;
  }, []);

  return { value, setValue, error, setError, load, update };
}

type ConfigPatch = Partial<SaveConfigInput>;

/** `config.json`: models, screen watching, the workspace, how Glimpse starts. */
export function useConfig() {
  const { value, error, load, update } = useStored<ConfigView, ConfigView & ConfigPatch>(api.getConfig, (next) =>
    api.saveConfig({ ...next, api_key: next.api_key ?? null })
  );
  return { cfg: value, error, load, update: useCallback((patch: ConfigPatch) => update((now) => ({ ...now, ...patch })), [update]) };
}
export type Config = Omit<ReturnType<typeof useConfig>, "cfg"> & { cfg: ConfigView };

/** The voice settings, and the state of the voice engine that comes with them. */
export function useVoice() {
  const { value, setValue, error, setError, update } = useStored<VoiceStatusView>(api.getVoiceStatus, (next) =>
    api.saveVoiceConfig(next.config)
  );
  return {
    voice: value,
    setVoice: setValue,
    error,
    setError,
    update: useCallback(
      (patch: Partial<VoiceConfigPayload>) => update((now) => ({ ...now, config: { ...now.config, ...patch } })),
      [update]
    ),
  };
}

type ControlPatch = Partial<UseApiConfigView> & { cloud_api_key?: string; clear_cloud_api_key?: boolean };

/** How Glimpse works the desktop: with which model, and how far it may go alone. */
export function useControl() {
  const { value, error, update } = useStored<UseApiConfigView, UseApiConfigView & ControlPatch>(api.getUseApiConfig, (next) =>
    api.saveUseApiConfig({ ...next, cloud_api_key: next.cloud_api_key ?? null })
  );
  return { control: value, error, update: useCallback((patch: ControlPatch) => update((now) => ({ ...now, ...patch })), [update]) };
}

export const useSelectionMenu = () => useStored(api.getSelectionMenuConfig, api.saveSelectionMenuConfig);
export const useBotsTalk = () => useStored(api.getBotsTalk, api.saveBotsTalk);
export const useNotify = () => useStored(api.getNotifyConfig, api.saveNotifyConfig);
export const usePermissions = () => useStored(api.getDomainPermissions, api.saveDomainPermissions);
