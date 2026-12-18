export const table: Record<string, number> = { a: 1 };
export function has(k: string): boolean {
  return k in table;
}
export const flags: Record<string, boolean> = { on: true };
export function hasFlag(k: string): boolean {
  return k in flags;
}
