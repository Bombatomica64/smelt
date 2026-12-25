// A tuple inside a module constant, written through the constant, is the tuple
// its other names hold.
const conf: { pair: [number, number] } = { pair: [1, 0] };
const held = conf.pair;
function show(label: string): void {
  console.log(label, conf.pair[0], conf.pair[1], held[0], held[1], held === conf.pair);
}
function assign(): void { conf.pair[0] = 2; }
function increment(): void { conf.pair[0]++; }
function add(): void { conf.pair[0] += 1; }
function destructure(): void { [conf.pair[0]] = [9]; }
function reverse(): void { conf.pair.reverse(); }
function sort(): void { conf.pair.sort(); }
function fill(): void { conf.pair.fill(7); }
show("start");
assign();
show("assign");
increment();
show("increment");
add();
show("add");
destructure();
show("destructure");
reverse();
show("reverse");
fill();
show("fill");
conf.pair[1] = 3;
sort();
show("sort");
class Grid { cells: number[] = [1, 2, 3, 4]; deep: { row: number[] } = { row: [5, 6, 7] }; }
const grid = new Grid();
const cells = grid.cells;
console.log(grid.cells.fill(0, 1, 3) === cells, cells.join());
console.log(grid.cells.copyWithin(0, 3) === cells, cells.join());
const row = grid.deep.row;
grid.deep.row.copyWithin(1, 0, 2).fill(9, 2);
grid.deep.row.length = 4 - 2;
console.log(row.join(), grid.deep.row.length);
const table: { [name: string]: number[] } = { a: [1, 2] };
const kept = table["a"]!;
table["a"]!.fill(3);
console.log(kept.join());
