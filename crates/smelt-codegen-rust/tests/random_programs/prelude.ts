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
interface Part { n: number; xs: number[] }
type Inner = { tag: "x"; n: number } | { tag: "y"; xs: number[] };
function showTexts(texts: string[]): string { return texts.map((text) => showText(text)).join(","); }
function showItems(items: Item[]): string { return items.map((item) => showItem(item)).join("|"); }
function cutTexts(texts: string[]): void { texts.shift(); }
function cutItems(items: Item[]): void { items.pop(); }
function cutKey<T>(map: Map<string, T>, key: string): void { map.delete(key); }
function showPart(part: Part): string { return showNumber(part.n) + showList(part.xs); }
function showInner(inner: Inner): string {
  return inner.tag === "x" ? "x" + showNumber(inner.n) : "y" + showList(inner.xs);
}
function showAny(x: number | string | number[] | Part | Inner | undefined): string {
  if (x === undefined) return "absent";
  if (typeof x === "number") return showNumber(x);
  if (typeof x === "string") return showText(x);
  if (Array.isArray(x)) return showList(x);
  return "tag" in x ? showInner(x) : showPart(x);
}
function reason(error: unknown): string { return error instanceof Error ? error.message : "not an Error"; }
