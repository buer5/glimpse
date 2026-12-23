import type { ToolCard } from "../types";

const VOICE_BRIEF_START = "<!--voice-brief-->";
const VOICE_BRIEF_END = "<!--/voice-brief-->";
const VOICE_PENDING_TAG = "<!--voice-pending-->";

export function splitVoiceBrief(content: string): { brief: string | null; pending: boolean; body: string } {
  const start = content.indexOf(VOICE_BRIEF_START);
  if (start < 0) {
    return { brief: null, pending: false, body: content };
  }
  const afterStart = content.slice(start + VOICE_BRIEF_START.length);
  const end = afterStart.indexOf(VOICE_BRIEF_END);
  if (end < 0) {
    return { brief: null, pending: false, body: content };
  }
  const brief = afterStart.slice(0, end).trim() || null;
  const rawRest = afterStart.slice(end + VOICE_BRIEF_END.length);
  const pending = rawRest.includes(VOICE_PENDING_TAG);
  const body = rawRest.replace(VOICE_PENDING_TAG, "").trim();
  return { brief, pending, body };
}

function cleanProtocolText(content: string): string {
  return content
    .replace(/```tool[\s\S]*?```/g, "")
    .replace(/```tool[\s\S]*$/, "")
    .replace(/```json\s*\{[\s\S]*?"action"\s*:\s*"(?:add|edit)"[\s\S]*?```/g, "")
    .replace(/```json\s*\{[\s\S]*?"action"\s*:\s*"(?:add|edit)"[\s\S]*$/, "")
    // Native call formats some models fall back to (`<|…|>Tool<|…|>{…}`), parsed by the backend.
    .replace(/<\|[\s\S]*$/, "")
    .split("\n")
    .filter((l) => !/^(AGENT|REMIND|INFO|WEB|LIFE|FOLLOWUP):/.test(l.trim().replace(/^`+/, "")))
    .join("\n")
    .trim();
}

/** Hides the agent protocol from the reader: tool blocks, structured JSON entry plans, and inline protocol lines. */
export function displayText(content: string): string {
  const { brief, body } = splitVoiceBrief(content);
  const cleanedBody = cleanProtocolText(body);
  if (cleanedBody) return cleanedBody;
  return brief ? cleanProtocolText(brief) : "";
}

/** Extracts silent follow-up suggestion chips from `FOLLOWUP: a | b` lines. */
export function extractFollowups(content: string): string[] {
  const out: string[] = [];
  for (const raw of content.split("\n")) {
    const clean = raw.trim().replace(/^`+|`+$/g, "");
    if (!clean.startsWith("FOLLOWUP:")) continue;
    const parts = clean
      .slice("FOLLOWUP:".length)
      .split(/[|｜]/)
      .map((s) => s.trim())
      .filter((s) => s.length > 0 && s.length <= 24);
    for (const p of parts) {
      if (!out.includes(p)) out.push(p);
    }
  }
  return out.slice(0, 3);
}

/** The tool call a stored `tool` message holds. */
export function parseCard(content: string): ToolCard | null {
  try {
    return JSON.parse(content) as ToolCard;
  } catch {
    return null;
  }
}
