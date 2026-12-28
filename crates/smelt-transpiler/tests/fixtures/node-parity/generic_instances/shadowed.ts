// Binders of one name, functions that call each other, what a closure captures and what is thrown.
interface Parcel { id: number; weight: number }
interface Ticket { code: string; seat: number }
type Goods = Parcel;
class Shelf<T> {
  items: T[] = [];
  put(item: T): this { this.items.push(item); return this; }
  swapped<T>(item: T): [T, number] { return [item, this.items.length]; }
}
function outer<T>(item: T): [string[], T[], T] {
  function inner<T>(held: T): T[] { return [held]; }
  const again = <T>(held: T): T => held;
  return [inner("s"), inner(item), again(item)];
}
const trace: string[] = [];
function evens<T>(items: readonly T[], at = 0): T[] {
  trace.push(`even ${at}`);
  return at >= items.length ? [] : [items[at], ...odds(items, at + 1)];
}
function odds<T>(items: readonly T[], at: number): T[] {
  trace.push(`odd ${at}`);
  return at >= items.length ? [] : evens(items, at + 1);
}
function counter<T>(first: T): { put: (item: T) => number; last: () => T } {
  let held = first;
  let count = 0;
  return { put: (item) => { held = item; count += 1; return count; }, last: () => held };
}
function checked<T>(item: T, holds: (item: T) => boolean): T {
  if (!holds(item)) throw new RangeError("refused");
  return item;
}
const parcel: Parcel = { id: 1, weight: 2 };
const ticket: Ticket = { code: "t", seat: 3 };
const goods: Goods = { id: 4, weight: 5 };
const [texts, held, same] = outer(parcel);
held[0].weight = 20;
console.log(texts, parcel.weight, same === parcel, outer(ticket)[2] === ticket, outer(goods)[1][0].id);
console.log(new Shelf<Parcel>().put(parcel).put(goods).swapped("x"), new Shelf<string>().swapped(ticket)[0].seat);
console.log(evens([parcel, goods, parcel])[1] === parcel, evens([ticket]).length, evens(["a", "b", "c"]), trace);
const parcels = counter(parcel);
const others = counter(goods);
const tickets = counter(ticket);
parcels.put(goods);
parcels.last().weight = 50;
console.log(goods.weight, parcels.put(parcel), others.put(goods), tickets.last() === ticket, others.last() === goods);
for (const ask of [() => checked(parcel, (p) => p.id === 1).id, () => checked(ticket, (t) => t.seat > 9).seat, () => checked(7, () => { throw new TypeError("asked"); })]) {
  try { console.log(ask()); } catch (error) { console.log((error as Error).name, (error as Error).message); }
}
