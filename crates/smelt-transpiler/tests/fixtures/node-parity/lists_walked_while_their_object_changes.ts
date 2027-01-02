// A list read from behind an object, another list, a record or a variable, walked by
// methods in a row whose callbacks write what it was read from.
class Box {
  items: string[] = ["a", "b", "c"];
  label: string = "l";
  sep: string = "-";
  start: number = 1;
  tags: string[] = ["t"];
}

/** An item that knows the object whose list holds it. */
class Part {
  owner: Shelf;
  name: string;
  constructor(owner: Shelf, name: string) {
    this.owner = owner;
    this.name = name;
  }
  toString(): string {
    this.owner.seen = this.owner.seen + this.name;
    return this.name;
  }
}
class Shelf {
  parts: Part[] = [];
  seen: string = "";
}

/** A list and a label behind accessors. */
class Guarded {
  #list: string[] = ["a", "b", "c"];
  #label: string = "l";
  get list(): string[] {
    return this.#list;
  }
  get label(): string {
    return this.#label;
  }
  set label(text: string) {
    this.#label = text;
  }
}

/** One that another view of it declares wider. */
interface Loose {
  items: string[];
  label: string | number;
}

type Shape = { kind: "one"; items: string[]; label: string } | { kind: "two"; items: string[]; label: string; more: number };

let shared: Box = new Box();
let grid: string[][] = [["a", "b"], ["c"]];
let held: Record<string, string[]> = { k: ["a", "b"] };
let words: string[] = ["a", "b"];
let wide: Shape = { kind: "one", items: ["a", "b"], label: "l" };
const quiet = (x: string): boolean => x !== "b";

function mark(x: string): string {
  shared.label = x;
  return x;
}
function markOf(box: Box, x: string): string {
  box.label = x;
  return x;
}

const cases: Record<string, () => unknown> = {
  // Through a second name of the object.
  nameFirst: () => secondFirst(shared, shared),
  nameLater: () => secondLater(shared, shared),
  nameOne: () => secondOne(shared, shared),
  nameListFirst: () => listFirst(shared, shared),
  nameListLater: () => listLater(shared, shared),
  nameTagsFirst: () => tagsFirst(shared, shared),
  nameTagsLater: () => tagsLater(shared, shared),
  nameSepFirst: () => sepFirst(shared, shared),
  nameSepLater: () => sepLater(shared, shared),
  nameSepOther: () => sepOther(shared, shared),
  nameStartEarlier: () => startEarlier(shared, shared),
  nameStartOwn: () => startOwn(shared, shared),
  nameStartOne: () => startOne(shared, shared),
  nameFind: () => findLater(shared, shared),
  nameSet: () => setLater(shared, shared),
  nameFlat: () => flatFirst(shared, shared),
  nameSort: () => collected(shared, shared),
  // Through a variable of the module, and a function that is called.
  moduleFirst: () => moduleFirst(shared),
  moduleLater: () => moduleLater(shared),
  callFirst: () => callFirst(shared),
  callLater: () => callLater(shared),
  callNamed: () => callNamed(shared),
  callOfFirst: () => callOfFirst(shared, shared),
  callOfLater: () => callOfLater(shared, shared),
  // Through the item.
  itemFirst: () => itemFirst(filled()),
  itemLater: () => itemLater(filled()),
  itemOne: () => itemOne(filled()),
  // A list in a list.
  gridFirst: () => gridFirst(grid, grid),
  gridLater: () => gridLater(grid, grid),
  gridOne: () => gridOne(grid, grid),
  gridModule: () => gridModule(),
  gridPush: () => gridPush(grid, grid),
  // A list in a record of lists.
  recordFirst: () => recordFirst(held, held),
  recordLater: () => recordLater(held, held),
  recordModule: () => recordModule(),
  // A variable given another list.
  letFirst: () => letFirst(),
  letLater: () => letLater(),
  letOne: () => letOne(),
  wordsFirst: () => wordsFirst(),
  wordsLater: () => wordsLater(),
  // Accessors.
  accessorFirst: () => accessorFirst(new Guarded()),
  accessorLater: () => accessorLater(new Guarded()),
  // A view of the object that is wider.
  viewFirst: () => viewFirst(shared, shared),
  viewLater: () => viewLater(shared, shared),
  // One method alone.
  aloneField: () => aloneField(shared, shared),
  aloneGrid: () => aloneGrid(grid, grid),
  aloneRecord: () => aloneRecord(held, held),
  aloneLet: () => aloneLet(),
  aloneModule: () => aloneModule(shared),
  aloneEach: () => aloneEach(shared),
  aloneView: () => aloneView(shared, shared),
  greatest: () => greatest(shared, shared),
  firstTwo: () => firstTwo(shared, shared),
  // A list of the field of a union.
  unionFirst: () => unionFirst(wide, wide),
  unionLater: () => unionLater(wide, wide),
};

function secondFirst(a: Box, b: Box): string {
  return a.items.map((x) => { b.label = x; return x + b.label; }).join("+") + a.label;
}
function secondLater(a: Box, b: Box): string {
  return a.items.filter(quiet).map((x) => { b.label = x; return x; }).join("+") + a.label;
}
function secondOne(a: Box, b: Box): string {
  return a.items.map((x) => { b.label = x; return x; }).length + a.label;
}
function listFirst(a: Box, b: Box): string {
  return a.items.map((x) => { b.items = [x]; return x; }).join("+") + a.items.join();
}
function listLater(a: Box, b: Box): string {
  return a.items.filter(quiet).map((x) => { b.items = [x]; return x; }).join("+") + a.items.join();
}
function tagsFirst(a: Box, b: Box): string {
  return a.items.map((x) => { b.tags = [x]; return x; }).filter(quiet).join("+") + a.tags.join();
}
function tagsLater(a: Box, b: Box): string {
  return a.items.filter(quiet).map((x) => { b.tags.push(x); return x; }).join("+") + a.tags.join();
}
function sepFirst(a: Box, b: Box): string {
  return a.items.map((x) => { b.sep = x; return x; }).join(a.sep);
}
function sepLater(a: Box, b: Box): string {
  return a.items.filter(quiet).map((x) => { b.sep = x; return x; }).join(a.sep);
}
function sepOther(a: Box, b: Box): string {
  return a.items.map((x) => { b.label = x; return x; }).join(a.sep) + a.label;
}
function startEarlier(a: Box, b: Box): number {
  return a.items.map((x) => { b.start = b.start + 1; return x.length; }).reduce((sum, n) => sum + n, a.start);
}
function startOwn(a: Box, b: Box): number {
  return a.items.filter(quiet).map((x) => x.length).reduce((sum, n) => { b.start = 50; return sum + n; }, a.start) + a.start;
}
function startOne(a: Box, b: Box): number {
  return a.items.reduce((sum, x) => { b.start = 50; return sum + x.length; }, a.start) + a.start;
}
function findLater(a: Box, b: Box): string {
  return (a.items.filter(quiet).find((x) => { b.label = x; return x === "c"; }) ?? "none") + a.label;
}
function setLater(a: Box, b: Box): string {
  return new Set(a.items.map((x) => { b.label = x; return x; })).size + a.label;
}
function flatFirst(a: Box, b: Box): string {
  return a.items.flatMap((x) => { b.label = x; return [x, x]; }).join("+") + a.label;
}
function collected(a: Box, b: Box): string {
  const made = a.items.map((x) => { b.label = x; return x; }).filter(quiet);
  return made.length + a.label;
}
function moduleFirst(a: Box): string {
  return a.items.map((x) => { shared.label = x; return x; }).join("+") + a.label;
}
function moduleLater(a: Box): string {
  return a.items.filter(quiet).map((x) => { shared.label = x; return x; }).join("+") + a.label;
}
function callFirst(a: Box): string {
  return a.items.map((x) => mark(x)).join("+") + a.label;
}
function callLater(a: Box): string {
  return a.items.filter(quiet).map((x) => mark(x)).join("+") + a.label;
}
function callNamed(a: Box): string {
  return a.items.map(mark).filter(quiet).join("+") + a.label;
}
function callOfFirst(a: Box, b: Box): string {
  return a.items.map((x) => markOf(b, x)).join("+") + a.label;
}
function callOfLater(a: Box, b: Box): string {
  return a.items.filter(quiet).map((x) => markOf(b, x)).join("+") + a.label;
}
function filled(): Shelf {
  const shelf = new Shelf();
  shelf.parts = [new Part(shelf, "p"), new Part(shelf, "q")];
  return shelf;
}
function itemFirst(shelf: Shelf): string {
  return shelf.parts.map(String).join("+") + shelf.seen;
}
function itemLater(shelf: Shelf): string {
  return shelf.parts.filter((p) => p.name !== "z").map((p) => { p.owner.seen = p.name; return p.name; }).join("+") + shelf.seen;
}
function itemOne(shelf: Shelf): string {
  return shelf.parts.map((p) => { p.owner.parts = []; return p.name; }).length + shelf.seen + shelf.parts.length;
}
function gridFirst(a: string[][], b: string[][]): string {
  return a[0].map((x) => { b[1] = [x]; return x; }).join("+") + a[1].join();
}
function gridLater(a: string[][], b: string[][]): string {
  return a[0].filter(quiet).map((x) => { b[1] = [x]; return x; }).join("+") + a[1].join();
}
function gridOne(a: string[][], b: string[][]): string {
  return a[0].map((x) => { b[0] = [x]; return x; }).length + a[0].join();
}
function gridModule(): string {
  return grid[0].map((x) => { grid[1] = [x]; return x; }).join("+") + grid[1].join();
}
function gridPush(a: string[][], b: string[][]): string {
  return a[0].filter(quiet).map((x) => { b.push([x]); return x; }).join("+") + a.length;
}
function recordFirst(a: Record<string, string[]>, b: Record<string, string[]>): string {
  return a["k"].map((x) => { b["j"] = [x]; return x; }).join("+") + a["j"].join();
}
function recordLater(a: Record<string, string[]>, b: Record<string, string[]>): string {
  return a["k"].filter(quiet).map((x) => { b["j"] = [x]; return x; }).join("+") + a["j"].join();
}
function recordModule(): string {
  return held["k"].map((x) => { held["k"] = [x]; return x; }).join("+") + held["k"].join();
}
function letFirst(): string {
  let xs = ["a", "b"];
  const made = xs.map((x) => { xs = [x]; return x; }).join("+");
  return made + xs.join();
}
function letLater(): string {
  let xs = ["a", "b"];
  const made = xs.filter(quiet).map((x) => { xs = [x]; return x; }).join("+");
  return made + xs.join();
}
function letOne(): string {
  let xs = ["a", "b"];
  const made = xs.map((x) => { xs = [x]; return x; }).length;
  return made + xs.join();
}
function wordsFirst(): string {
  return words.map((x) => { words = [x]; return x; }).join("+") + words.join();
}
function wordsLater(): string {
  return words.filter(quiet).map((x) => { words = [x]; return x; }).join("+") + words.join();
}
function accessorFirst(a: Guarded): string {
  const b = a;
  return a.list.map((x) => { b.label = x; return x; }).join("+") + a.label;
}
function accessorLater(a: Guarded): string {
  const b = a;
  return a.list.filter(quiet).map((x) => { b.label = x; return x; }).join("+") + a.label;
}
function viewFirst(a: Box, b: Loose): string {
  return a.items.map((x) => { b.label = x; return x; }).join("+") + b.label;
}
function viewLater(a: Loose, b: Box): string {
  return a.items.filter(quiet).map((x) => { b.label = x; return x; }).join("+") + a.label;
}
function aloneField(a: Box, b: Box): string {
  return String(a.items.some((x) => { b.items = [x]; return x === "b"; })) + a.items.join();
}
function aloneGrid(a: string[][], b: string[][]): string {
  return String(a[0].every((x) => { b[0] = [x]; return x === "a"; })) + a[0].join();
}
function aloneRecord(a: Record<string, string[]>, b: Record<string, string[]>): string {
  return a["k"].findIndex((x) => { b["k"] = [x]; return x === "b"; }) + a["k"].join();
}
function aloneLet(): string {
  let xs = ["a", "b"];
  const found = xs.find((x) => { xs = [x]; return x === "b"; });
  return found + xs.join();
}
function aloneModule(a: Box): string[] {
  return a.items.flatMap((x) => { shared.label = x; return [x, a.label]; });
}
function aloneEach(a: Box): string {
  a.items.forEach(mark);
  return a.label;
}
function aloneView(a: Loose, b: Box): string[] {
  return a.items.map((x) => { b.label = x; return x + a.label; });
}
function greatest(a: Box, b: Box): string {
  return Math.max(...a.items.map((x) => { b.label = x; return x.length; })) + a.label;
}
function firstTwo(a: Box, b: Box): string[] {
  return a.items.filter((x) => { b.label = x; return x !== "a"; }).map((x) => x + x);
}
function unionFirst(a: Shape, b: Shape): string {
  return a.items.map((x) => { b.label = x; return x; }).join("+") + a.label;
}
function unionLater(a: Shape, b: Shape): string {
  return a.items.filter(quiet).map((x) => { b.label = x; return x; }).join("+") + a.label;
}

for (const [name, run] of Object.entries(cases)) {
  shared = new Box();
  grid = [["a", "b"], ["c"]];
  held = { k: ["a", "b"] };
  words = ["a", "b"];
  wide = { kind: "one", items: ["a", "b"], label: "l" };
  console.log(name, run());
}
