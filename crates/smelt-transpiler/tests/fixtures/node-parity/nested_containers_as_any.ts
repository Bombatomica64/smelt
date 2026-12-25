// A container inside another one is the same object through `any`, at every depth.
const inner = [1, 2];
const rows: any = [[inner]];
rows[0][0][0] = 9;
rows[0][0].push(3);
inner.push(4);
console.log(inner.join(), rows[0][0].length, rows[0][0] === inner);

const cells: number[][][] = [[[1]], [[2]]];
const loose: any = cells;
loose[1][0][0] = 20;
loose[0].push([5]);
console.log(JSON.stringify(cells), loose[0].length);

const byName = new Map<string, number[][]>([["a", [[1]]]]);
const groups: any = [byName];
groups[0].get("a")[0].push(2);
console.log(JSON.stringify(byName.get("a")));

const tags = [new Set(["x"])];
const sets: any = new Map<string, Set<string>[]>([["t", tags]]);
sets.get("t")[0].add("y");
console.log(tags[0].size, sets.get("t")[0].has("y"));

const counts: Record<string, number>[][] = [[{ a: 1 }]];
const all: any = counts;
all[0][0].b = 2;
console.log(JSON.stringify(counts));

class Grid { rows: number[][] = [[1, 2], [3]]; }
const grid = new Grid();
const seen: any = grid;
seen.rows[1][0] = 30;
seen.rows[0].push(7);
console.log(JSON.stringify(grid.rows));
