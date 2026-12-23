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
import { IconButton } from "../../shared/ui";
import { fileName } from "./turns";

const GLYPHS: [RegExp, (props: { className?: string }) => ReactNode][] = [
  [/\.(png|jpe?g|gif|webp|bmp)$/i, FileImageIcon],
  [/\.(pdf|docx?|txt|md|rtf|pptx?)$/i, FileIcon],
  [/\.(xlsx?|csv|tsv)$/i, FileSheetIcon],
  [/\.(zip|rar|7z|tar|gz)$/i, FileArchiveIcon],
  [/\.(mp4|mov|mkv|avi|webm)$/i, FileVideoIcon],
  [/\.(mp3|wav|flac|m4a|ogg)$/i, FileAudioIcon],
  [/\.(rs|ts|tsx|js|jsx|py|go|java|c|cpp|h|cs|json|toml|ya?ml|html|css|sh|ps1)$/i, FileCodeIcon],
];

/** The files that go along with the next message; a picture shows itself. */
export function Attachments({ drop, onClear }: { drop: DroppedPayload; onClear: () => void }) {
  const remove = (path: string) => {
    const rest = drop.files.filter((f) => f !== path);
    if (rest.length === 0) onClear();
    // Reads the rest again, so that the text and the picture of this one are gone too.
    else void api.stageDroppedPaths(rest).catch(() => {});
  };
  return (
    <div className="flex flex-wrap gap-1 pb-1">
      {drop.files.map((path) => {
        const name = fileName(path);
        const image = drop.images.find((i) => i.path === path);
        const Glyph = GLYPHS.find(([kind]) => kind.test(name))?.[1] ?? FileGenericIcon;
        return (
          <span key={path} title={path} className="composer-along min-w-0 max-w-full !h-[34px] !pl-[7px] gap-2 !rounded-xl">
            {image ? (
              <img src={`data:${image.mime};base64,${image.base64}`} alt="" className="w-5 h-5 shrink-0 rounded-sm object-cover" />
            ) : (
              <Glyph className="w-4 h-4 ml-[3px] shrink-0 text-[var(--text-muted)]" />
            )}
            <span className="min-w-0 truncate">{name}</span>
            <IconButton label={`不带 ${name}`} size="sm" onClick={() => remove(path)} className="mr-[3px]">
              <CloseIcon />
            </IconButton>
          </span>
        );
      })}
    </div>
  );
}
