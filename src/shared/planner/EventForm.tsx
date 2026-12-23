import { useState } from "react";
import { CustomSelect } from "../CustomSelect";
import { DateInput, TimeInput } from "../Pickers";
import { EVENT_REPEATS, useEventDraft } from "./agenda";
import { dayAfter } from "../schedule";
import type { EventRepeat, OwnEvent } from "../types";
import { Fold } from "../panels";

/** Makes an event, or changes `event`: every occurrence of it when it repeats. What, and when; the rest folds away. */
export function EventForm({
  event,
  day,
  time,
  onClose,
}: {
  event: OwnEvent | null;
  day: string;
  /** `HH:MM` a new event starts at; without one, the next full hour of today or nine in the morning. */
  time?: string;
  onClose: () => void;
}) {
  const draft = useEventDraft(event, day, onClose, time);
  const { title, allDay, startDay, startTime, endDay, endTime, repeat, until, location, notes, error } = draft;
  const [across, setAcross] = useState(false);
  const spans = across || endDay !== startDay;
  const rest = [repeat && EVENT_REPEATS.find((r) => r.value === repeat)?.label, location, notes].filter(Boolean).join(" · ");

  /** On one day, an end before the start means the day after. */
  const endAt = (at: string) => {
    draft.setEndTime(at);
    if (!spans) draft.setEndDay(at > startTime ? startDay : dayAfter(startDay, 1));
  };

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        draft.save();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.stopPropagation();
        onClose();
      }}
      className="space-y-1.5"
    >
      <input
        autoFocus
        aria-label="标题"
        value={title}
        onChange={(e) => draft.setTitle(e.target.value)}
        placeholder="什么事"
        className="ui-input w-full"
      />
      <div className="grid grid-cols-[minmax(0,1fr)_108px] gap-1.5">
        <DateInput ariaLabel="开始日期" value={startDay} onChange={(v) => draft.moveStart(v, startTime)} className={allDay ? "col-span-2" : ""} />
        {!allDay && <TimeInput ariaLabel="开始时间" value={startTime} onChange={(v) => draft.moveStart(startDay, v)} />}
        {spans ? (
          <DateInput ariaLabel="结束日期" value={endDay} onChange={draft.setEndDay} className={allDay ? "col-span-2" : ""} />
        ) : (
          !allDay && <span className="self-center pr-1.5 text-right text-ui text-[var(--text-muted)]">到</span>
        )}
        {!allDay && <TimeInput ariaLabel="结束时间" value={endTime} onChange={endAt} />}
      </div>
      <div className="-ml-1 flex">
        <button type="button" aria-pressed={allDay} data-active={allDay} onClick={() => draft.setAllDay(!allDay)} className="ui-chip">
          全天
        </button>
        {!spans && (
          <button type="button" onClick={() => setAcross(true)} className="ui-chip">
            不止一天
          </button>
        )}
      </div>
      <div className="-mx-row">
        <Fold title="重复、地点、备注" value={rest} start={rest !== ""}>
          <div className="px-row pb-2 space-y-1.5">
            <div className="grid grid-cols-2 gap-1.5">
              <CustomSelect
                ariaLabel="重复"
                value={repeat}
                options={EVENT_REPEATS}
                onChange={(v) => draft.setRepeat(v as EventRepeat | "")}
                className={repeat ? "" : "col-span-2"}
              />
              {repeat && (
                <DateInput
                  ariaLabel="重复到哪天为止"
                  title="不填就一直重复"
                  value={until}
                  onChange={draft.setUntil}
                  clearable
                  placeholder="到哪天为止"
                />
              )}
            </div>
            <input aria-label="地点" value={location} onChange={(e) => draft.setLocation(e.target.value)} placeholder="地点或会议链接" className="ui-input w-full" />
            <input aria-label="备注" value={notes} onChange={(e) => draft.setNotes(e.target.value)} placeholder="备注" className="ui-input w-full" />
          </div>
        </Fold>
      </div>
      <div className="flex items-center justify-end gap-1.5">
        <span className={`flex-1 min-w-0 text-ui ${error ? "text-[var(--danger)]" : "text-[var(--text-muted)]"}`}>
          {error || (event?.repeat && "改动会用到每一次")}
        </span>
        <button type="button" onClick={onClose} className="ui-btn">
          取消
        </button>
        <button type="submit" disabled={!title.trim()} className="ui-btn-primary">
          保存
        </button>
      </div>
    </form>
  );
}
