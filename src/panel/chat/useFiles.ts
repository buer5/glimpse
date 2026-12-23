import { useCallback, useEffect, useRef, useState, type ClipboardEvent } from "react";
import { readImage } from "../../shared/composeImages";
import { api } from "../../shared/ipc";
import { usePanelStore } from "../store";

/** Files let go over the window or pasted into the box: they go along with the next message. */
export function useFiles(focus: () => void) {
  const { stagedDrop } = usePanelStore();
  const [over, setOver] = useState(false);
  const staged = useRef<string[]>([]);
  staged.current = stagedDrop?.files ?? [];

  const take = useCallback(
    (paths: string[]) => {
      if (paths.length === 0) return;
      void api.stageDroppedPaths([...new Set([...staged.current, ...paths])]).catch(() => {});
      focus();
    },
    [focus]
  );

  useEffect(() => {
    const un = api.onFileDrag((ev) => {
      setOver(ev.kind === "enter");
      if (ev.kind === "drop") take(ev.paths);
    });
    return () => {
      void un.then((fn) => fn());
    };
  }, [take]);

  const paste = (e: ClipboardEvent) => {
    if (!e.clipboardData.types.includes("Files")) return;
    e.preventDefault();
    // Taken right away: the event holds nothing any more after the first await.
    const images = Array.from(e.clipboardData.files).filter((f) => f.type.startsWith("image/"));
    void api.clipboardFilePaths().then(async (paths) => {
      if (paths.length > 0) {
        take(paths);
        return;
      }
      // A screenshot has no file behind it, so it gets one.
      const saved = await Promise.all(
        images.map((f) =>
          readImage(f)
            .then(({ base64, mime }) => api.savePastedImage(base64, mime))
            .catch(() => null)
        )
      );
      take(saved.filter((p) => p !== null));
    });
  };

  return { over, paste };
}
