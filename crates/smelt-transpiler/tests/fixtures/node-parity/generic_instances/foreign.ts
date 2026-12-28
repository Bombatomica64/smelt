// E: a generic function used as a value; shadowed binders.
interface Parcel { id: number; weight: number }
function same<T>(value: T): T { return value; }
function twice<T>(value: T, step: (value: T) => T): T { return step(step(value)); }
class Shelf<T> { items: T[] = []; put(item: T): this { this.items.push(item); return this; }
  pick<U>(read: (item: T) => U): U[] { return this.items.map((item) => read(item)); } }
class Shop<T> { shelves: Shelf<T>[]; constructor(shelves: Shelf<T>[]) { this.shelves = shelves; } }
const shop: Shop<Parcel> = new Shop([new Shelf(), new Shelf()]);
shop.shelves[0].put({ id: 1, weight: 3 });
const p: Parcel = { id: 2, weight: 5 };
console.log(twice(p, same) === p, twice(2, same) + 1, shop.shelves[0].pick((i) => i.weight)[0] + 1, shop.shelves[1].items.length);
