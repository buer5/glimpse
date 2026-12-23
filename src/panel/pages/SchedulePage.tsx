import { useHost } from "../../shared/host";
import type { ScheduleView } from "../../shared/types";
import { Pivot } from "../../shared/ui";
import { Artifacts } from "./schedule/Artifacts";
import { Events } from "./schedule/Events";
import { Reminders } from "./schedule/Reminders";
import { Routines } from "./schedule/Routines";

const VIEWS: { id: ScheduleView; label: string }[] = [
  { id: "events", label: "日程" },
  { id: "reminders", label: "提醒" },
  { id: "routines", label: "例行" },
  { id: "made", label: "成品" },
];

/** What has a time: the calendar, reminders, what runs by itself, and what it made. */
export function SchedulePage() {
  const { scheduleView, setScheduleView } = useHost();
  const title = <Pivot label="日程的几个部分" items={VIEWS} active={scheduleView} onChange={setScheduleView} />;
  if (scheduleView === "events") return <Events title={title} />;
  if (scheduleView === "reminders") return <Reminders title={title} />;
  if (scheduleView === "routines") return <Routines title={title} />;
  return <Artifacts title={title} />;
}
