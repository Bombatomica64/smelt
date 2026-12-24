// The right side of a write removes the object the left side read first. The
// write goes to that object, and the container stays as the right side left it.
interface Item {
  v: number;
}
class Part {
  constructor(public v: number) {}
}
const three = (): Item[] => [{ v: 1 }, { v: 2 }, { v: 3 }];
const show = (label: string, xs: Item[], held: Item): void => {
  console.log(label, xs.length, JSON.stringify(xs), held.v);
};

function viaPop(): void {
  const xs = three();
  const held = xs[2]!;
  xs[2]!.v += xs.pop()!.v;
  show("pop +=", xs, held);
  const ys = three();
  const last = ys[2]!;
  ys[2]!.v = ys.pop()!.v + 1;
  show("pop =", ys, last);
  const zs = three();
  const first = zs[0]!;
  zs[0]!.v += zs.pop()!.v;
  show("pop other", zs, first);
}
function viaShiftSplice(): void {
  const xs = three();
  const held = xs[0]!;
  xs[0]!.v = xs.shift()!.v + 10;
  show("shift", xs, held);
  const ys = three();
  const middle = ys[1]!;
  ys[1]!.v += ys.splice(1, 1)[0]!.v;
  show("splice", ys, middle);
}
function viaLength(): void {
  const xs = three();
  const held = xs[1]!;
  xs[1]!.v = xs.length = 0;
  show("length", xs, held);
  let ys = three();
  const old = ys;
  ys[0]!.v = (ys = []).length + 7;
  console.log("rebound", ys.length, JSON.stringify(old));
}
function viaKeys(): void {
  const names = new Map<string, Item>();
  names.set("a", { v: 1 });
  const held = names.get("a")!;
  names.get("a")!.v = names.delete("a") ? 5 : 6;
  console.log("map", names.size, held.v);
  const record: Record<string, Item> = { a: { v: 1 }, b: { v: 2 } };
  const kept = record["a"]!;
  const drop = (): number => {
    delete record["a"];
    return 9;
  };
  record["a"]!.v = drop();
  console.log("record", Object.keys(record).join(), kept.v);
}
class Bag {
  items: Part[] = [new Part(1), new Part(2)];
  groups: Record<string, Part[]> = { a: [new Part(1), new Part(2)] };
  drop(): number {
    const gone = this.items.pop();
    this.groups["a"]!.pop();
    return gone ? gone.v : 0;
  }
  write(): string {
    const held = this.items[1]!;
    const grouped = this.groups["a"]![1]!;
    this.items[1]!.v = this.drop() + 20;
    this.items = [new Part(1), new Part(2)];
    this.groups["a"] = [new Part(1), grouped];
    this.groups["a"]![1]!.v += this.drop();
    return `${this.items.length} ${this.groups["a"]!.length} ${held.v} ${grouped.v}`;
  }
}
function viaRows(): void {
  const grid = [[1], [2]];
  const row = grid[1]!;
  grid[1]![0] += grid.pop()![0]!;
  console.log("grid", JSON.stringify(grid), row.join());
}
viaPop();
viaShiftSplice();
viaLength();
viaKeys();
console.log(new Bag().write());
viaRows();
const shared = three();
const last = shared[2]!;
const cut = (): number => shared.pop()!.v;
shared[2]!.v += cut();
show("module", shared, last);
