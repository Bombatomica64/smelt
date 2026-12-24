// Array literals passed where the call decides their type.
class Shelf<T> {
  items: T[] = [];
  addAll(items: T[]): this { this.items.push(...items); return this; }
  merge<U>(rows: U[], more: U[]): U[] { rows.push(...more); return rows; }
  static of<T>(first: Shelf<T>, items: T[]): Shelf<T> { return first.addAll(items); }
}
function join<T>(into: T[], items: T[]): T[] { into.push(...items); return into; }
function grid<T>(into: T[][], rows: T[][]): T[][] { into.push(...rows); return into; }
const wide: (number | string)[] = ["a"];
console.log(join(wide, [1, 2]) === wide, wide, join(wide, []) === wide, wide.length);
const nulls: (number | null)[] = []; join(nulls, [1]); join(nulls, [null]); join(nulls, [2, null]); console.log(nulls);
const rows: (number | null)[][] = []; console.log(grid(rows, [[1], [null, 2]]) === rows, rows);
const shelf = new Shelf<number | null>(); Shelf.of(shelf, [1]).addAll([null]); console.log(shelf.items, shelf.merge(nulls, [9]) === nulls, nulls.length);
class A { a = 1; } class B extends A { b = 2; }
const as: A[] = [new A()]; const b = new B(); join(as, [b]); console.log(as.length, as[1] === b, as);
console.log(join<number | undefined>([undefined], [1]), join([], [3]));
// An empty list no other argument types: the call infers `never`.
function pairs<T>(items: T[], size: number): T[][] { return size === 0 ? [[]] : items.map((item) => [item]); }
console.log(pairs([], 0), pairs([], 1), pairs([[]], 1), pairs([[], [1]], 1));
