interface Row { n: number }
interface Tree { name: string; kids: Tree[]; tags?: string[] }
class Grid {
  cells: number[][] = [];
  use(cells: number[][]): number { this.cells = cells; cells[0].push(9); cells.push([7]); return cells.length; }
  names(names: string[]): string[] { names.push("x"); return names; }
  rows(rows: Row[]): Row[] { rows.push({ n: 5 }); return rows; }
  tree(tree: Tree): number { tree.kids.push({ name: "new", kids: [] }); (tree.tags ??= []).push("t"); return tree.kids.length; }
  groups(groups: Record<string, number[]>): number { groups["a"].push(3); groups["b"] = [1]; return Object.keys(groups).length; }
  pair(pair: [number[], string]): number { pair[0].push(1); return pair[0].length; }
  sum(...lists: number[][]): number { let total = 0; for (const list of lists) for (const item of list) total += item; return total; }
  sort(xs: number[]): void { xs.sort((a, b) => a - b); }
  maybe(xs: number[] | null): number { if (xs === null) return -1; xs.pop(); return xs.length; }
  wide(xs: (string | number)[]): number { xs.push("w"); return xs.length; }
}
class Box<T> {
  items: T[] = [];
  fill(items: T[]): number { this.items = items; items.push(items[0]); return items.length; }
}
class NumberBox extends Box<number> { total(): number { return this.items.reduce((a, b) => a + b, 0); } }
function t(name: string, f: () => unknown): void {
  try { console.log(name, f()); } catch (e) { console.log(name, "threw", (e as Error).message); }
}
const grid = new Grid();
const g: any = grid;
const cells: any = JSON.parse("[[1],[2]]");
const inner: any = cells[0];
t("nested", () => g.use(cells) + " " + JSON.stringify(cells) + " " + JSON.stringify(inner) + " " + (inner === cells[0]));
inner.push(10);
cells.push([8]);
t("caller", () => JSON.stringify(grid.cells) + " " + ((grid.cells as unknown) === cells) + " " + grid.cells[0].length);
const names: any = ["b", "a"];
const alias: any = names;
t("answer", () => g.names(names) === alias);
t("twice", () => g.names(names).length + " " + alias.join());
names[0] = "changed"; names.length = 2;
t("after", () => alias.join() + " " + names.length + " " + names.includes("a") + " " + [...alias].length);
t("walk", () => { const out: unknown[] = []; for (const item of names) out.push(item); names.forEach((item: unknown) => out.push(item)); return out.join(); });
const rows: any = [{ n: 1 }];
const row: any = rows[0];
t("rows", () => { const got = g.rows(rows); row.n = 40; return got[0].n + " " + (got[0] === row) + " " + rows.length; });
const tree: any = { name: "root", kids: [{ name: "kid", kids: [] }] };
t("tree", () => g.tree(tree) + " " + g.tree(tree.kids[0]) + " " + JSON.stringify(tree));
const groups: any = { a: [1, 2] };
t("groups", () => g.groups(groups) + " " + JSON.stringify(groups));
groups.c = [4];
t("groups again", () => g.groups(groups) + " " + Object.keys(groups).join() + " " + ("c" in groups));
const first: any = [4, 5];
t("pair", () => g.pair([first, "s"]) + " " + first.join());
t("rest", () => g.sum([1], [2, 3], first));
const unsorted: any = [3, 1, 2];
t("sort", () => { g.sort(unsorted); return unsorted.join(); });
t("maybe", () => g.maybe(null) + " " + g.maybe(unsorted) + " " + unsorted.join());
const mixed: any = [1, "a"];
t("mixed", () => g.wide(mixed) + " " + mixed.join());
const whole: any = [1, 2];
const all: unknown[] = whole;
t("also a list", () => { const kept = g.sum(whole); return kept + " " + all.length + " " + whole.length; });
const box: any = new NumberBox();
const given: any = [2, 3];
t("generic", () => box.fill(given) + " " + given.join() + " " + box.total());
names.push(5);
t("other kind", () => names.join() + " " + typeof names[2]);
delete groups.c;
t("deleted", () => JSON.stringify(groups) + " " + Object.entries(groups).length);
console.log(cells, groups, names);
