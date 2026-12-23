// A value read as present unwraps where it is used, and an absent one is never replaced by a default.
const obj = { f: function (a?: number, c = 1): number { return (a ?? 7) + c; }, h: (a?: string, c = "z"): string => (a ?? "none") + c };
console.log(obj.f(), obj.f(2), obj.h(), obj.h("q"));
type Row = { id: number; ok?: boolean; name?: string };
const rows: Row[] = [{ id: 1, ok: true, name: "a" }, { id: 2 }, { id: 3, ok: false, name: "" }];
console.log(rows.filter((r) => r.ok).length, rows.some((r) => r.ok), rows.every((r) => r.ok), rows.filter((r) => r.name).length, rows.findIndex((r) => r.ok === false));
const counts: Record<string, number> = { a: 1 };
const names: Record<string, string> = { a: "x" };
function inArray(k: string): string { const xs = [counts[k], 5]; return xs.length + ":" + xs[0] + ":" + JSON.stringify(xs); }
function inNames(k: string): string { const xs = [names[k], "w"]; return xs.length + ":" + xs[0] + ":" + xs.join("|"); }
console.log(inArray("a"), inArray("zz"), inNames("a"), inNames("zz"));
type Box = { size: number };
function total(xs: number[], by: number): number { return xs.reduce((sum, x) => sum + x * by, 0); }
function rows2<T>(table: T[][]): number { return table.length; }
function label(box: Box, tag: string): string { return tag + box.size; }
class Shelf { constructor(readonly box: Box, readonly name: string) {} put(xs: number[]): number { return xs.length + this.box.size; } }
function pass(xs: number[] | null | undefined, by: number | undefined, box: Box | null, tag?: string): string {
  if (!xs || by === undefined || box === null || tag === undefined) { return "absent"; }
  const shelf = new Shelf(box, tag);
  return total(xs, by) + label(box, tag) + shelf.put(xs) + shelf.name;
}
console.log(pass([1, 2], 3, { size: 4 }, "t"), pass(null, 3, { size: 4 }, "t"), pass(undefined, 1, null), pass([], 0, { size: 0 }, ""));
function table<T>(given: T[][] | null | undefined): number { if (!given) { return -1; } given = given.filter((row) => row.length > 0); return rows2(given); }
console.log(table([[1], []]), table(null), table(undefined));
function moved(xs: number[] | null): string {
  if (xs === null) { return "none"; }
  const drop = (): number => { xs = null; return 1; };
  return String(total(xs, drop()));
}
console.log(moved([5]), moved(null));
function lookup(output: Record<string, unknown[]>, key: unknown | undefined): number { const r = output[key as string]; return r === undefined ? -1 : r.length; }
console.log(lookup({ a: [1] }, "a"), lookup({ a: [1] }, undefined));
const maybe = (n: number): string | undefined => (n > 1 ? "s" + n : undefined);
console.log([1, 2, 3].filter((n) => maybe(n)).length, [1, 2, 3].map((n) => maybe(n) ?? "-").join(","));
