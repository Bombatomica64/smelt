// A generic function forwards a list literal of its own type parameter.
function fill<T>(items: T[]): T[] { return items; }
function make<T>(a: T, b: T): T[] { return fill([a, b]); }
function pairs<A, B>(rows: [A, B][]): Map<A, B> { return new Map(rows); }
function one<A, B>(a: A, b: B): Map<A, B> { return pairs([[a, b]]); }
function nested<T>(a: T): T[][] { return rows([[a], [a, a]]); }
function rows<T>(items: T[][]): T[][] { return items; }
function last<T>(...items: T[]): T { return items[items.length - 1]; }
function pick<T>(a: T, b: T): T { return last(a, b, a); }
function forward<T>(...items: T[]): T { return last(...items); }
function ahead<T>(first: T, items: T[]): T { return last(first, ...items, ...items); }
function where<T>(items: T[], wanted: T): number[] { return [items.indexOf(wanted), items.lastIndexOf(wanted), items.indexOf(wanted, 1)]; }
class Shelf<T> {
  items: T[] = [];
  constructor(first: T) { this.items.push(first); }
  at(item: T): string { return `${this.items.indexOf(item)} ${this.items.includes(item)}`; }
}
console.log(make(1, 2), make("a", "b"), make<number | null>(1, null));
console.log(one("k", 1), one(1, null as string | null), nested("x"));
console.log(pick(1, 2), pick("a", "b"), forward(1, 2, 3));
console.log(where([1, 2, 1], 1), where(["a", "b"], "b"));
console.log(new Shelf(NaN).at(NaN), new Shelf("a").at("a"), new Shelf<number | null>(null).at(null));
const maybe: (number | null)[] = [4, null];
console.log(ahead(1, [2, 3]), ahead("a", []), ahead<number | null>(1, [null]), last<number | null>(1, ...[2, 3]), last(...maybe));
