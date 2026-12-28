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
