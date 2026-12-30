export function install(): void {
  globalThis.visits = 0;
  globalThis.last = undefined;
  globalThis.total = 0;
  globalThis.settings = { name: "old", retries: 2, tags: ["a"] };
  globalThis.announce = (text) => `<${text}>`;
}
export const count = (): number => visits;
export function label(): string { return `${last ?? "none"}:${visits}`; }
export function reset(): void {
  visits = -1;
  last = undefined;
}
