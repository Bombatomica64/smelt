// A method takes callbacks of the class's own type, left out, given, or in a list.
interface Parcel { id: number }
class Shelf<T> {
  items: T[] = [];
  put(item: T): this { this.items.push(item); return this; }
  mapped<U>(fallback: U, read?: (item: T) => U): U[] { return this.items.map((item) => read ? read(item) : fallback); }
  kept(tests: ((item: T) => boolean)[]): T[] { return this.items.filter((item) => tests.every((test) => test(item))); }
  each(seen?: (item: T, at: number) => void): number { this.items.forEach((item, at) => { if (seen) seen(item, at); }); return this.items.length; }
}
class Tall<T> extends Shelf<T[]> { deepest(): number { return Math.max(...this.items.map((row) => row.length)); } }
function through<V>(shelf: Shelf<V>, read?: (item: V) => string): string { return shelf.mapped("none", read).join("+"); }
const shelf = new Shelf<Parcel>().put({ id: 1 }).put({ id: 2 });
const seen: string[] = [];
console.log(shelf.mapped(0), shelf.mapped(0, (p) => p.id), shelf.mapped("", (p) => `#${p.id}`));
console.log(shelf.kept([(p) => p.id > 1, (p) => p.id < 9])[0] === shelf.items[1], shelf.kept([]).length);
console.log(shelf.each(), shelf.each((p, at) => { p.id += at; seen.push(`${p.id}`); }), seen, shelf.items);
const tall = new Tall<number>(); tall.put([1, 2]); tall.put([3]);
console.log(tall.mapped(0, (row) => row.length), tall.kept([(row) => row.includes(3)]), tall.deepest());
console.log(through(shelf), through(shelf, (p) => String(p.id)), through(new Shelf<number>().put(4), (n) => n.toFixed(1)));
// A list of functions is typed by the arguments beside it, as a function is.
function chosen<T>(items: T[], tests: ((item: T) => boolean)[]): T[] { return items.filter((item) => tests.every((test) => test(item))); }
console.log(chosen([1, 5, 9], [(n) => n < 9, (n) => n > 1]), chosen(shelf.items, [(p) => p.id === 3])[0] === shelf.items[1], chosen(["a"], []));
