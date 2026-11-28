/** Token counts are shown in millions everywhere: `0.00359M`, `1.25M`, `12.5M`. */
export function formatM(n: number): string {
  const m = n / 1_000_000;
  if (m === 0) return "0M";
  return `${m >= 10 ? Number(m.toFixed(1)) : m >= 1 ? Number(m.toFixed(2)) : Number(m.toPrecision(3))}M`;
}
