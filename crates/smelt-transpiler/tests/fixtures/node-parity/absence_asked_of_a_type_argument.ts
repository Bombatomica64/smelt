// Which absent value a value of a type parameter is, for each kind of type
// argument that can hold one, and for those that cannot.
class Box { constructor(public size: number) {} }
interface Note { text: string }
type Shape = Box | string | null;

function kind<T>(value: T): string {
  if (value == null) { return value === undefined ? "undefined" : "null"; }
  return value === null || value === undefined ? "neither, yet found" : "present";
}
function negated<T>(value: T): string {
  return `${value != null} ${value !== null} ${value !== undefined}`;
}
function rank<T>(value: T): number { return value === null ? 1 : value === undefined ? 2 : 0; }
function kept<T>(value: T, all: T[]): T[] { if (value !== null) { all.push(value); } return all; }
class Cell<T> {
  constructor(private held: T) {}
  isEmpty(): boolean { return this.held == null; }
  isNull(): boolean { return this.held === null; }
}
function show<T>(name: string, value: T): void {
  console.log(name, kind(value), negated(value), rank(value), kept(value, []).length);
  const cell = new Cell(value);
  console.log(cell.isEmpty(), cell.isNull());
}

const values: unknown[] = [null, undefined, 0, "", { a: 1 }];
for (const value of values) { show("unknown", value); }
const shapes: Shape[] = [new Box(1), "s", null];
for (const shape of shapes) { show("union", shape); }
const texts: (string | undefined)[] = ["t", undefined];
for (const text of texts) { show("optional", text); }
const notes: (Note | null)[] = [{ text: "n" }, null];
for (const note of notes) { show("nullable", note); }
const both: (number | null | undefined)[] = [1, null, undefined];
for (const one of both) { show("both", one); }
show("null", null);
show("undefined", undefined);
show("number", 0);
show("class", new Box(2));
show("list", [1]);
show("function", () => 1);
const numbers: number[] = [5];
show("missing", numbers[3]);
show("missing asserted", numbers[3]!);
console.log(rank(numbers[0]), rank([null][0]), kept("a", ["b"]).join());

// Each absent value asked for by itself, of types that can be absent and of types
// that only hold one inside.
function asks<T>(value: T): string { return `${value === null} ${value === undefined}`; }
const count: (number | null)[] = [3, null];
for (const one of count) { console.log("number or null", asks<number | null>(one)); }
const word: (string | undefined)[] = ["w", undefined];
for (const one of word) { console.log("string or undefined", asks<string | undefined>(one)); }
interface Held<V> { inner: V }
const helds: (Held<number | null> | null)[] = [{ inner: null }, null];
for (const one of helds) { console.log("record or null", asks<Held<number | null> | null>(one)); }
const lists: ((number | null)[] | string | null)[] = [[null], "l", null];
for (const one of lists) { console.log("list, string or null", asks<(number | null)[] | string | null>(one)); }
const maybeLists: ((number | null)[] | string | undefined)[] = [[null], "m", undefined];
for (const one of maybeLists) { console.log("list, string or undefined", asks<(number | null)[] | string | undefined>(one)); }
console.log("list", asks<(number | null)[]>([null]));
function passed<U>(value: U): string { return asks<U | null>(value) + " " + asks<U[]>([value]); }
console.log("passed on", passed<number | null>(null), passed<string | undefined>(undefined), passed<number>(1));
