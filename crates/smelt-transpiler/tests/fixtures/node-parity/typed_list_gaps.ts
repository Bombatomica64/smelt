// A write past the end of a typed list, and a `length` that grows one. Node leaves empty slots, which read as `undefined`;
// a typed list holds its element type's default there (docs/null-and-undefined.md).
export {};

function put(xs: number[], index: number): string {
  xs[index] = 9;
  return `${xs.length} ${xs.join("|")}`;
}
console.log(put([1, 2], 1), put([1, 2], 2), put([1, 2], 4));

const words: string[] = ["a"];
words[3] = "d";
console.log(words.length, words[0], words[3], words.map((word) => word.length).join("|"));

const rows: number[][] = [];
rows[2] = [5];
console.log(rows.length, rows[2][0], rows.map((row) => row.length).join("|"));

// The list Hono's router builds: slot 0 is never written and never read.
const replacements: number[] = [];
let capture = 0;
for (const handler of [7, 8]) replacements[++capture] = handler;
console.log(replacements.length, replacements[1], replacements[2]);

// Growing by `length` fills the same way, for every spelling of the store.
function grow(xs: number[], length: number): string {
  xs.length = length;
  return `${xs.length} ${xs[0]}`;
}
console.log(grow([1, 2], 5), grow([1, 2], 2), grow([1, 2], 1));
words.length += 2;
console.log(words.length, words[3]);
const cells: number[][] = [];
cells.length = 3;
console.log(cells.length);
cells[0] = [1];
cells[2] = [];
cells[2].push(4);
console.log(cells[0].length, cells[2].length);

const maybe: (string | undefined)[] = ["a"];
maybe.length = 3;
console.log(maybe.length, maybe[1] === undefined, maybe[2]);

class Shelf {
  slots: (number | null | undefined)[] = [1];
}
const shelf = new Shelf();
const alias = shelf.slots;
shelf.slots.length = 4;
console.log(alias.length, shelf.slots[3] === undefined, shelf.slots[3] === null);

try {
  shelf.slots.length = -1;
} catch (error) {
  console.log(String(error), shelf.slots.length);
}

// Each filled slot is a list of its own.
const grid: number[][] = [];
grid[3] = [9];
grid[0] = grid[0] ?? [];
grid[0].push(1);
console.log(grid[0].length, (grid[1] ?? []).length);
const beds: number[][] = [];
beds.length = 3;
beds[0] = beds[0] ?? [];
beds[0].push(1);
console.log(beds.length, beds[0].length, (beds[1] ?? []).length);

// The same array seen as `unknown[]` grows with it.
const typed: number[] = [1];
const view: unknown[] = typed;
typed.length = 3;
console.log(view.length, view === typed);
view.push(4);
console.log(typed.length, typed[3]);

// A list inside a module constant is one shared list, and fills like any other.
const conf = { rows: [1], names: ["a"] };
const rowsAlias = conf.rows;
function extend(): number {
  conf.rows[3] = 7;
  conf.names.length = 3;
  return conf.rows.length;
}
console.log(extend(), rowsAlias.length, conf.rows[3], rowsAlias[3], conf.rows === rowsAlias, conf.names.length);
