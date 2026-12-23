import { useCallback, useEffect, useState } from "react";
import { api } from "../ipc";
import type { Artifact } from "../types";
import { reminderTime } from "./reminders";

/** Make: the longer pieces routines wrote, newest first. */
export function useArtifacts() {
  const [list, setList] = useState<Artifact[] | null>(null);
  const refresh = useCallback(() => {
    api.listArtifacts().then(setList).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const un = api.onLifeUpdated(refresh);
    return () => {
      un.then((fn) => fn());
    };
  }, [refresh]);
  return { list, refresh };
}

/** One piece being read or touched up: its text, and what can be done with it. */
export function useArtifactDraft(artifact: Artifact, onGone: () => void) {
  const [title, setTitle] = useState(artifact.title);
  const [body, setBody] = useState(artifact.body);
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [note, setNote] = useState("");
  const [error, setError] = useState("");
  const act = (done: Promise<unknown>) => {
    setError("");
    done.catch((e) => setError(String(e)));
  };
  return {
    title,
    setTitle,
    body,
    setBody,
    editing,
    setEditing,
    deleting,
    setDeleting,
    error,
    status: note || `${reminderTime(artifact.created_at)} · ${body.length} 字`,
    dirty: title !== artifact.title || body !== artifact.body,
    save: () =>
      act(
        api.saveArtifact(artifact.id, title, body).then(() => {
          setEditing(false);
          setNote("已保存");
        })
      ),
    exportFile: () =>
      act(api.exportArtifact(title.trim() || artifact.title, body).then((path) => path && setNote(`已导出到 ${path}`))),
    remove: () => act(api.deleteArtifact(artifact.id).then(onGone)),
  };
}

/** The first words of a piece, without its Markdown marks. */
export const excerptOf = (body: string, length = 60) => body.replace(/[#*`>\-\n]+/g, " ").trim().slice(0, length);
