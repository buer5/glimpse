import { useState } from "react";
import { READ_ALOUD_MAX, type Kept } from "../../shared/agent/AnswerBar";
import { api } from "../../shared/ipc";
import { useStable } from "../../shared/useStable";
import { speechText } from "../../shared/useVoice";

interface KeptAnswer extends Kept {
  memoryId?: string;
  noteId?: string;
}

/** What was done with the answers, by the id of their last words. */
export type KeptAnswers = Readonly<Record<string, KeptAnswer | undefined>>;

export interface AnswerActions extends Record<string, (...args: never[]) => unknown> {
  ask: (text: string) => void;
  quote: (text: string) => void;
  again: () => void;
  readAloud: (text: string) => void;
  star: (id: string) => void;
  toMemory: (id: string, text: string) => void;
  toNote: (id: string, text: string) => void;
  notUseful: (id: string, text: string) => void;
}

const MEMORY_MAX = 200;
const NOTE_MAX = 120;

/** What can be done with the answers of a conversation. `page` does what takes its box or its history. */
export function useAnswers(page: { ask: (text: string) => void; quote: (text: string) => void; again: () => void; fail: (e: unknown) => void }) {
  const [kept, setKept] = useState<KeptAnswers>({});
  const mark = (id: string, change: Partial<KeptAnswer>) => setKept((cur) => ({ ...cur, [id]: { ...cur[id], ...change } }));
  const act = useStable<AnswerActions>({
    ask: page.ask,
    quote: page.quote,
    again: page.again,
    readAloud: (text) => void api.voiceSpeak(speechText(text, READ_ALOUD_MAX)).catch(page.fail),
    star: (id) => mark(id, { starred: !kept[id]?.starred }),
    toMemory: (id, text) => {
      const had = kept[id]?.memoryId;
      const done = had
        ? api.deleteMemory(had).then(() => mark(id, { memory: false, memoryId: undefined }))
        : api
            .upsertMemory({ category: "偏好", scene: "对话沉淀", content: text.slice(0, MEMORY_MAX) })
            .then((item) => mark(id, { memory: true, memoryId: item.id }));
      done.catch(page.fail);
    },
    toNote: (id, text) => {
      const had = kept[id]?.noteId;
      const done = had
        ? api.deleteLifeNote(had).then(() => mark(id, { note: false, noteId: undefined }))
        : api.addLifeNote(text.slice(0, NOTE_MAX)).then((item) => mark(id, { note: true, noteId: item.id }));
      done.catch(page.fail);
    },
    notUseful: (id, text) =>
      void api
        .submitNegativeFeedback("对话", "Glimpse", text.slice(0, NOTE_MAX))
        .then(() => mark(id, { downvoted: true }))
        .catch(page.fail),
  });
  return { kept, act };
}
