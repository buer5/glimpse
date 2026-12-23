import { useState, type ReactNode } from "react";
import { api } from "../ipc";
import { itemsOn, itemText, type Agenda, type ItemText } from "./agenda";
import { eventLink } from "../schedule";
import type { CalendarEvent, OwnEvent } from "../types";
import { Checkbox } from "../ui";
import { MenuButton } from "../menu";
import { Unfold } from "../panels";
import { EventForm } from "./EventForm";

/** What one day holds, as lines for a list. An event opens in place, with what can be done to it. */
export function DayEntries({
  agenda,
  day,
  open,
  onOpen,
}: {
  agenda: Agenda;
  day: string;
  /** The key of the entry that is open. */
  open: string | null;
  onOpen: (key: string | null) => void;
}) {
  const [editing, setEditing] = useState<OwnEvent | null>(null);
  return (
    <>
      {itemsOn(agenda, day).map((item) => {
        const text = itemText(item, day, agenda.now);
        if (item.kind === "event") {
          return editing?.id === item.event.id ? (
            <div key={item.key} className="ui-line">
              <EventForm event={editing} day={day} onClose={() => setEditing(null)} />
            </div>
          ) : (
            <EventEntry
              key={item.key}
              event={item.event}
              text={text}
              open={open === item.key}
              onToggle={() => onOpen(open === item.key ? null : item.key)}
              onEdit={() => void api.calendarEvent(item.event.id).then(setEditing)}
            />
          );
        }
        if (item.kind === "date") {
          return (
            <div key={item.key} className="ui-line">
              <Entry text={text} />
            </div>
          );
        }
        const done = () => (item.kind === "reminder" ? agenda.completeReminder(item.reminder.id) : agenda.finishTodo(item.note.id));
        return (
          <div key={item.key} className="ui-line">
            <Entry text={text} end={<Checkbox checked={false} label={`完成：${text.title}`} onChange={done} />} />
          </div>
        );
      })}
    </>
  );
}

const TONE = { accent: "text-[var(--accent-text)]", danger: "text-[var(--danger)]" };

/** One thing on a day: when, what, and the rest in a muted line. */
function Entry({ text, end }: { text: ItemText; end?: ReactNode }) {
  const { lead, tone, title, dim, meta } = text;
  return (
    <span className="grid grid-cols-[38px_minmax(0,1fr)_auto] items-start gap-2 text-left">
      <span className={`pt-px text-ui font-mono-num ${tone ? TONE[tone] : "text-[var(--text-muted)]"}`}>{lead}</span>
      <span className="min-w-0">
        <span className={`block break-words ${dim ? "text-[var(--text-muted)]" : ""}`}>{title}</span>
        {meta && <span className="block text-ui text-[var(--text-muted)] break-words">{meta}</span>}
      </span>
      {end}
    </span>
  );
}

function EventEntry({
  event,
  text,
  open,
  onToggle,
  onEdit,
}: {
  event: CalendarEvent;
  text: ItemText;
  open: boolean;
  onToggle: () => void;
  onEdit: () => void;
}) {
  const [error, setError] = useState("");
  const link = eventLink(event);
  const own = !event.calendar;
  const remove = (onlyDay: string | null) => void api.deleteCalendarEvent(event.id, onlyDay).catch((e) => setError(String(e)));

  if (!own && !link) {
    return (
      <div className="ui-line">
        <Entry text={text} />
      </div>
    );
  }
  return (
    <div data-active={open} className="ui-list-item ui-line !p-0">
      <button type="button" aria-expanded={open} onClick={onToggle} className="block w-full px-row py-[9px] cursor-pointer">
        <Entry text={text} />
      </button>
      <Unfold open={open}>
        <div className="pb-2 pl-[50px] pr-2 flex flex-wrap items-center gap-1">
          {link && (
            <a href={link} target="_blank" rel="noreferrer" title={link} className="ui-chip !text-[var(--accent-text)]">
              打开链接
            </a>
          )}
          {own && (
            <>
              <button type="button" onClick={onEdit} className="ui-chip">
                编辑
              </button>
              <MenuButton
                label="删除这个日程"
                align="start"
                className="ui-chip"
                items={
                  event.repeat
                    ? [
                        { label: "只取消这一次", tone: "danger", onPick: () => remove(event.start.slice(0, 10)) },
                        { label: "删除每一次", tone: "danger", onPick: () => remove(null) },
                      ]
                    : [{ label: "确认删除", tone: "danger", onPick: () => remove(null) }, { label: "取消" }]
                }
              >
                删除
              </MenuButton>
            </>
          )}
        </div>
        {error && <p className="px-row pb-2 text-ui text-[var(--danger)]">{error}</p>}
      </Unfold>
    </div>
  );
}
