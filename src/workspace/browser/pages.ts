import { useEffect, useState } from "react";

/** A page kept by address: a bookmark, or one opened lately. */
export interface SavedPage {
  url: string;
  title: string;
  at: number;
}

/** A list of pages kept in this window's storage under `key`. */
export function useSavedPages(key: string) {
  const [pages, setPages] = useState<SavedPage[]>(() => JSON.parse(localStorage.getItem(key) ?? "[]"));
  useEffect(() => localStorage.setItem(key, JSON.stringify(pages)), [key, pages]);
  return [pages, setPages] as const;
}

export function hostOf(url: string): string {
  try {
    return new URL(url).hostname.replace(/^www\./, "");
  } catch {
    return url;
  }
}

/** What was typed in the address field: an address, or words to search for. */
export function addressOf(text: string): string {
  if (/^https?:\/\//i.test(text)) return text;
  if (/^(localhost|\d{1,3}(\.\d{1,3}){3})(:\d+)?([/?#]\S*)?$/i.test(text)) return `http://${text}`;
  if (/^\S+\.[a-z]{2,}(:\d+)?([/?#]\S*)?$/i.test(text)) return `https://${text}`;
  return `https://www.bing.com/search?q=${encodeURIComponent(text)}`;
}
