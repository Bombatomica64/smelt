interface Item { n: number; s: string; xs: number[]; o?: number }
function showNumber(x: number): string { return Object.is(x, -0) ? "-0" : String(x); }
function showText(s: string): string { return "<" + s + ">"; }
function showList(xs: number[]): string { return "[" + xs.map((x) => showNumber(x)).join(",") + "]"; }
function showMaybe(x: number | undefined): string { return x === undefined ? "absent" : showNumber(x); }
function showItem(item: Item): string {
  return showNumber(item.n) + showText(item.s) + showList(item.xs) + showMaybe(item.o);
}
function showCounts(counts: Record<string, number>): string {
  return Object.keys(counts).map((key) => key + "=" + showNumber(counts[key] ?? 0)).join(";");
}
function showGroups(groups: Record<string, number[]>): string {
  return Object.keys(groups).map((key) => key + "=" + showList(groups[key] ?? [])).join(";");
}
function reason(error: unknown): string { return error instanceof Error ? error.message : "not an Error"; }
