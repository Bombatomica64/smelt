// A method that writes a list it is given writes the caller's list.
class Shelf<T> {
  items: T[] = [];
  name: string;
  constructor(name: string, first?: T) { this.name = name; if (first !== undefined) this.items.push(first); }
  fill(rows: T[]): T[] { rows.push(...this.items); return rows; }
  merge<U>(rows: U[], more: U[]): U[] { rows.push(...more); return rows; }
  into<U>(rows: U[], make: (item: T) => U): number { for (const item of this.items) rows.push(make(item)); return rows.length; }
  static top<U>(rows: U[], item: U): U[] { rows.unshift(item); return rows; }
  static put<U>(rows: U[], item: U): U[] { rows.push(item); return rows; }
  static mark(rows: unknown[], tag: string): number { return rows.push(tag); }
  static both(rows: (string | number)[]): void { rows.push("b"); }
  note(rows: unknown[]): void { rows.push(this.name); }
  either(rows: (string | number)[]): void { rows.push(`e${this.name}`); }
}
class Plain { log(rows: string[], more: string): number { rows.push(more); return rows.length; } }
const nulls: (number | null)[] = [];
const shelf = new Shelf<number | null>("s", 3); shelf.items.push(null);
console.log(shelf.fill(nulls) === nulls, nulls, shelf.merge(nulls, [9]) === nulls, nulls.length);
const words: string[] = ["w"];
console.log(shelf.into(words, (item) => `${item}`), words, Shelf.top(words, "t") === words, words);
Shelf.top(nulls, null); shelf.merge(words, ["m"]); console.log(nulls, words);
shelf.note(words); shelf.either(words); console.log(words, new Plain().log(words, "p"), words.length);
function pass<A>(box: Shelf<A>, rows: A[], item: A): A[] { box.fill(rows); box.merge(rows, rows.slice(0, 1)); return Shelf.put(Shelf.top(rows, item), item); }
console.log(pass(shelf, nulls, null) === nulls, nulls, pass(new Shelf<string>("q", "z"), words, "i") === words, words);
console.log(Shelf.put(words, "u") === words, Shelf.mark(words, "k"), Shelf.put(nulls, 5) === nulls); Shelf.both(words);
console.log(words.slice(-3), nulls.slice(-2));
// The list a method hands back inside a generic function is the caller's too.
function kept<A>(box: Shelf<A>, rows: A[], item: A): boolean { const same = box.fill(rows); same.push(item); return same === rows && same.length === rows.length; }
console.log(kept(shelf, nulls, 8), nulls.slice(-2), kept(new Shelf<string>("k", "y"), words, "last"), words.slice(-2));
