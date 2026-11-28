import type { ReactNode } from "react";
import {
  CloseIcon,
  FileArchiveIcon,
  FileAudioIcon,
  FileCodeIcon,
  FileGenericIcon,
  FileIcon,
  FileImageIcon,
  FileSheetIcon,
  FileVideoIcon,
} from "../../shared/icons";
import { api } from "../../shared/ipc";
import type { DroppedPayload } from "../../shared/types";

const IMAGE_EXT = /\.(png|jpe?g|gif|webp|bmp)$/i;

function fileIcon(name: string) {
  const cls = "w-4 h-4";
  if (IMAGE_EXT.test(name)) return <FileImageIcon className={cls} />;
  if (/\.(pdf|docx?|txt|md|rtf|pptx?)$/i.test(name)) return <FileIcon className={cls} />;
  if (/\.(xlsx?|csv|tsv)$/i.test(name)) return <FileSheetIcon className={cls} />;
  if (/\.(zip|rar|7z|tar|gz)$/i.test(name)) return <FileArchiveIcon className={cls} />;
  if (/\.(mp4|mov|mkv|avi|webm)$/i.test(name)) return <FileVideoIcon className={cls} />;
  if (/\.(mp3|wav|flac|m4a|ogg)$/i.test(name)) return <FileAudioIcon className={cls} />;
  if (/\.(rs|ts|tsx|js|jsx|py|go|java|c|cpp|h|cs|json|toml|ya?ml|html|css|sh|ps1)$/i.test(name)) {
    return <FileCodeIcon className={cls} />;
  }
  return <FileGenericIcon className={cls} />;
}

function Row({
  thumb,
  name,
  sub,
  onRemove,
}: {
  thumb: ReactNode;
  name: string;
  sub?: string;
  onRemove: () => void;
}) {
  return (
    <div className="group ui-pop flex items-center gap-2.5 min-w-0">
      <span className="w-9 h-9 shrink-0 rounded-[8px] overflow-hidden bg-[var(--bg-subtle)] flex items-center justify-center text-[var(--text-secondary)]">
        {thumb}
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-[12px] text-[var(--text-primary)]">{name}</span>
        {sub && <span className="block truncate text-[10.5px] text-[var(--text-muted)] font-mono-num">{sub}</span>}
      </span>
      <button
        type="button"
        title="移除"
        onClick={onRemove}
        className="ui-icon-btn !w-6 !h-6 opacity-0 group-hover:opacity-100 focus:opacity-100"
      >
        <CloseIcon className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}

/**
 * What is attached to the next message, inside the composer above the text: one row per file
 * with its type icon or image thumbnail, the name, and the path beneath.
 */
export function Attachments({ drop, onClear }: { drop: DroppedPayload; onClear: () => void }) {
  // Removing one file re-reads the rest, so its text and image leave the message too.
  const removeFile = (path: string) => {
    const rest = drop.files.filter((f) => f !== path);
    if (rest.length === 0) onClear();
    else api.stageDroppedPaths(rest).catch(() => {});
  };
  return (
    <div className="px-3 pt-3 space-y-2 max-h-44 overflow-y-auto glass-scroll">
      {drop.files.map((path) => {
        const name = path.split(/[\\/]/).pop() ?? path;
        const image = drop.images.find((i) => i.path === path);
        const thumb = image ? (
          <img src={`data:${image.mime};base64,${image.base64}`} alt="" className="w-full h-full object-cover" />
        ) : (
          fileIcon(name)
        );
        return <Row key={path} thumb={thumb} name={name} sub={path} onRemove={() => removeFile(path)} />;
      })}
    </div>
  );
}
