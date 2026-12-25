// A class whose union spells its own type parameter.
class Bag<T> {
  items: (T | number)[];
  constructor(items: (T | number)[]) { this.items = items; }
  add(item: T | number): number { return this.items.push(item); }
  nulls(): number { let n = 0; for (const i of this.items) if (i === null) n++; return n; }
}
class Slot<T> { held: T | number; constructor(held: T | number) { this.held = held; } }
function bag<T>(x: T): Bag<T> { return new Bag<T>([x, 1]); }
function slot<T>(x: T): Slot<T> { return new Slot<T>(x); }
const b = bag("a"); b.add(2); b.add("c");
console.log(b.items, b.items.length, b.nulls());
const own: (string | number)[] = ["z"]; const shared = new Bag<string>(own); shared.add(5);
console.log(own);
