// A subclass that adds only a method, held where its base class is expected and
// read by code that has no static type for it.
class Item {
  readonly id: number;
  constructor(id: number) { this.id = id; }
  label(): string { return `item ${this.id}`; }
}
class Priced extends Item {
  price(): number { return this.id * 10; }
}
class Sale extends Priced {
  discount(): number { return this.price() / 2; }
}
class Shelf {
  readonly first: Item;
  constructor(first: Item) { this.first = first; }
}

function has(value: any, name: string): boolean { return typeof value[name] === "function"; }
function probe<T>(value: T): string {
  return `${has(value, "label")} ${has(value, "price")} ${has(value, "discount")}`;
}
function made(sale: boolean): Item { return sale ? new Sale(4) : new Item(5); }

const plain: Item = new Item(1);
const priced: Item = new Priced(2);
const between: Priced = new Sale(3);
console.log(probe(plain), "|", probe(priced), "|", probe(between));

const shelf: Item[] = [plain, priced];
shelf.push(between);
shelf.unshift(made(true));
console.log(shelf.map((item) => probe(item)).join(" | "));
console.log(probe(new Shelf(priced).first), "|", probe(made(false)));

const named: Map<string, Item> = new Map();
named.set("sale", between);
const found = named.get("sale");
console.log(found === undefined ? "none" : probe(found));

// The method runs on the object itself.
const late: any = shelf[0];
console.log(late.discount(), late.label(), shelf.length);

// Nothing reads these without a type: they stay plain values.
class Point { readonly x: number;
  constructor(x: number) { this.x = x; } }
class Marked extends Point { mark(): string { return `at ${this.x}`; } }
function across(point: Point): number { return point.x; }
console.log(across(new Marked(7)), new Marked(8).mark());
