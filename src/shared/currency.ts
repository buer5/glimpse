/** The USD → CNY rate costs are shown at; the user sets it next to the model prices. */
const KEY = "glimpse.usdCny";
export const DEFAULT_USD_CNY = 7.2;

export function usdToCny(): number {
  const saved = Number(localStorage.getItem(KEY));
  return saved > 0 ? saved : DEFAULT_USD_CNY;
}

export function setUsdToCny(rate: number) {
  if (rate > 0) localStorage.setItem(KEY, String(rate));
}
