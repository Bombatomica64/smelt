// A `Map` or `Set` reached through an element, a field or a lookup is the one stored there.
function build(n: number): number {
  const sets = [new Set<number>(), new Set<number>()];
  sets[1].add(4);
  sets[n % 2].add(n);
  const maps = Array.from({ length: 3 }, () => new Map<string, number>());
  maps[0].set("k", 1);
  maps[n].delete("k");
  const rows = [1, 2].map(() => new Map<number, number[]>());
  rows[0].set(1, [2]);
  rows[0].get(1)!.push(3);
  return sets[1].size + maps[0].size + maps[1].size + rows[0].get(1)!.length;
}
console.log(build(1));

const sets: Set<number>[] = [new Set([1]), new Set([2])];
sets[1].add(4);
sets[0].delete(1);
console.log(sets[1].size, sets[0].size, [...sets[1]].join());
const maps: Map<string, number>[] = [new Map(), new Map()];
maps[0].set("k", 1);
maps[0].set("k", 2).set("j", 3);
maps[1].clear();
console.log(maps[0].get("k"), maps[0].size, maps[1].size);
const same = maps[0];
maps[0].delete("k");
console.log(same.has("k"));

const grid: { cells: Map<string, Set<number>>[] } = { cells: [new Map()] };
grid.cells[0].set("x", new Set());
grid.cells[0].get("x")!.add(7);
console.log(grid.cells[0].get("x")!.has(7));
const byName: Record<string, Set<string>> = { a: new Set() };
byName["a"].add("z");
byName.a.add("y");
console.log([...byName.a].join());
const groups = new Map<string, Map<string, number>[]>([["g", [new Map()]]]);
groups.get("g")![0].set("n", 5);
console.log(groups.get("g")![0].get("n"));

function touch(given: Set<string>[], i: number): boolean {
  given[i].add("t");
  return given[i].delete("u");
}
const given = [new Set(["u"])];
console.log(touch(given, 0), [...given[0]].join());
const pair: [Set<number>, Map<string, number>] = [new Set(), new Map()];
pair[0].add(1);
pair[1].set("a", 2);
console.log(pair[0].size, pair[1].get("a"));
