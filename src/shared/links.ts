import { api } from "./ipc";

/** Web links clicked anywhere in this window open in the big window's built-in browser. */
export function openLinksInBrowser() {
  document.addEventListener(
    "click",
    (e) => {
      if (e.defaultPrevented || e.button !== 0) return;
      const a = (e.target as HTMLElement | null)?.closest?.("a[href]");
      if (!(a instanceof HTMLAnchorElement) || !/^https?:/i.test(a.href)) return;
      e.preventDefault();
      void api.browserOpen(a.href);
    },
    true
  );
}
