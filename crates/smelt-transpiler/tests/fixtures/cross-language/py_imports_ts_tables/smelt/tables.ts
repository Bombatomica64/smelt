export const RATES: Record<string, number> = { eur: 1.5, usd: 2.5 };
export const KNOWN = new Set<string>(["eur", "usd"]);
export const WALKED: Record<string, number> = { b: 1.5, a: 2.5 };
export function rate(name: string): number { return RATES[name] ?? -1.5; }
export function walked(name: string): number { return WALKED[name] ?? -1.5; }
