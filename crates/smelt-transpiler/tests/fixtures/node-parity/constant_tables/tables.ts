// The first table is only asked for a key, here and by who imports it. The second is asked
// here and written by who imports it.
export const EXPORTED: Record<string, string> = { left: "<", right: ">" };
export const WRITTEN: Record<string, number> = { a: 1 };
export function sign(name: string): string { return EXPORTED[name] ?? "?"; }
export function written(name: string): number { return WRITTEN[name] ?? 0; }
