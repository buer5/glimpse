import { useCallback, useEffect, useRef, useState } from "react";
import { api } from "../../shared/ipc";
import type { BrowserState } from "../../shared/types";

const NO_PAGE: BrowserState = {
  url: "",
  title: "",
  loading: false,
  open: true,
  agent: false,
  paused: false,
  active_tab: null,
  agent_tab: null,
  tabs: [],
  last_download: null,
};

/** The built-in browser beside a conversation. `onShow` runs when there is a page to look at: you opened one, or an
 *  agent did (`byAgent`) while the browser was closed. */
export function useBrowserPanel(onShow: (byAgent: boolean) => void) {
  const [state, setState] = useState<BrowserState>(NO_PAGE);
  const [open, setOpen] = useState(false);
  const openRef = useRef(open);
  openRef.current = open;
  useEffect(() => {
    const show = (byAgent: boolean) => {
      openRef.current = true;
      setOpen(true);
      onShow(byAgent);
    };
    let wasOpen = false;
    const follow = (s: BrowserState) => {
      const opened = s.open && !wasOpen;
      wasOpen = s.open;
      setState(s);
      if (opened && !openRef.current) show(s.agent);
    };
    api.browserState().then(follow).catch(() => {});
    const subs = [api.onBrowser(follow), api.onBrowserShow(() => show(false))];
    return () => {
      subs.forEach((un) => un.then((fn) => fn()));
    };
  }, [onShow]);
  const turn = useCallback((on: boolean) => {
    openRef.current = on;
    setOpen(on);
    void api.browserPanel(on);
  }, []);
  const close = useCallback(() => turn(false), [turn]);
  const toggle = useCallback(() => turn(!openRef.current), [turn]);
  return { state, open, close, toggle };
}
