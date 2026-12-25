// Destructuring into fields, private and static members, setters, elements and keys.
export {};
class Box {
  size = 0;
  items: number[] = [];
  static count = 0;
  #hidden = 1;
  get twice(): number {
    return this.size * 2;
  }
  set twice(n: number) {
    this.size = n / 2;
  }
  fill(xs: number[]): number {
    [this.size, ...this.items] = xs;
    [this.#hidden] = xs;
    [Box.count] = [Box.count + 1];
    return this.#hidden;
  }
}
const box = new Box();
console.log(box.fill([4, 5, 6]), box.size, box.items.join(), Box.count);
({ a: box.twice, b: box.items[1] } = { a: 10, b: 1 });
console.log(box.size, box.items.join());
let total = 0;
let label = "none";
function set(o: { total: number; label?: string }): void {
  ({ total, label = "default" } = o);
}
set({ total: 3 });
console.log(total, label);
set({ total: 4, label: "x" });
console.log(total, label);
const rec: Record<string, number> = {};
({ a: rec["k"], b: rec.j } = { a: 1, b: 2 });
console.log(JSON.stringify(rec));
const key = "b" as const;
let got = 0;
({ [key]: got } = { b: 12 });
console.log(got);
// Callbacks that only write the variables around them, or read them in a key or a default.
function tally(pairs: [number, number][]): string {
  let low = 0;
  let high = 0;
  let last = 0;
  let named = 0;
  const name = "b";
  const spare = 9;
  pairs.forEach((pair) => {
    [low, high] = pair;
  });
  pairs.forEach((pair) => {
    for (last of pair) {
    }
  });
  pairs.forEach(() => {
    const record: Record<string, number> = {};
    ({ [name]: named = spare } = record);
  });
  return [low, high, last, named].join();
}
console.log(
  tally([
    [1, 2],
    [3, 4],
  ]),
);
