// `!` between links, chains in conditions, `??`, and `await` inside; numbers.
const log: string[] = [];
function note<T>(name: string, value: T): T { log.push(name); return value; }
function flush(label: string): void { console.log(label, log.join(" ")); log.length = 0; }
class Item {
  parts: (Item | undefined)[] = [];
  id: number;
  constructor(id: number) { this.id = id; }
  next(): Item | undefined { return note(`next${this.id}`, this.id > 2 ? undefined : new Item(this.id + 1)); }
  me(): Item { return this; }
  add(n: number): Item { return new Item(this.id + n); }
  size(): number { return note(`size${this.id}`, this.id); }
}
function start(id: number): Item | undefined { return note("start", id < 0 ? undefined : new Item(id)); }
console.log(start(0)?.next()!.next()?.id); flush("bang");
console.log(start(-1)?.next()!.next()?.id); flush("bang absent");
if (start(0)?.next()?.size()) console.log("yes"); flush("condition");
if (!start(9)?.next()?.size()) console.log("no"); flush("negated");
console.log(start(9)?.next()?.size() ?? note("fallback", 5)); flush("fallback");
console.log(start(0)?.next()?.size() ?? note("fallback", 5)); flush("no fallback");
console.log(start(1)?.next()?.size().toFixed(2), start(9)?.next()?.size().toFixed(2)); flush("numbers");
const n: number | undefined = [2.5, 3][note("i", 0)];
console.log(n?.toFixed(1), n?.toString()); flush("number");
async function later(id: number): Promise<Item | undefined> { return note("later", id < 0 ? undefined : new Item(id)); }
async function main(): Promise<void> {
  console.log((await later(0))?.next()?.next()?.id); flush("await");
  console.log((await later(-1))?.next()?.next()?.id); flush("await absent");
  const o = new Item(0); o.parts = [new Item(1), undefined];
  const maybe: Item | null = start(0) ? o : null;
  console.log(maybe?.parts?.[note("k", 0)]?.next()?.id); flush("index");
  const gone: Item | null = start(-1) ? o : null;
  console.log(gone?.parts?.[note("k", 0)]?.next()?.id); flush("index absent");
  console.log(gone?.parts[note("k", 0)]?.next()?.id); flush("plain index absent");
  console.log(gone?.me().add(note("by", 2)).id, maybe?.me().add(note("by", 2)).id); flush("plain argument");
  console.log(gone?.parts.slice(note("from", 0)).length, maybe?.parts.slice(note("from", 0)).length); flush("list argument");
}
main();
