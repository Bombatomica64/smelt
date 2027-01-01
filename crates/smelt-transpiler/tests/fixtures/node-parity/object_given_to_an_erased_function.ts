// A call keeps the type parameters of its caller erased when it hands a value of the one
// on as a value of the other.
function crosses<A, B>(from: A, into: B[]): void {
  into.push(from as unknown as B);
}

interface Box<V> {
  value: V;
}

class Cell<V> {
  items: V[] = [];
  box: Box<V>;
  heard?: (value: V) => string;
  constructor(public value: V) {
    this.box = { value };
  }
  get(): V {
    return this.value;
  }
  set(value: V): this {
    this.value = value;
    return this;
  }
  name(): string {
    return "cell";
  }
}

// What the function writes in the object, its list and its record is the caller's.
function write<T, U>(cell: Cell<T>, items: T[], into: U[]): string {
  crosses(items[9], into);
  cell.value = items[1];
  cell.items.push(items[0]);
  cell.box.value = items[1];
  const said = cell.heard ? cell.heard(items[0]) : "-";
  return said + cell.set(items[0]).items.length;
}
const words = new Cell("a");
words.heard = (word) => word.toUpperCase();
const list = words.items;
const box = words.box;
console.log(write(words, ["x", "y"], [1]), words.value, words.get(), words.items);
console.log(words.items === list, words.box === box, box.value);
const counts = new Cell(1);
console.log(write(counts, [5, 6], [1]), counts.get() + 1, counts.box.value);

// The object answers as itself: the same one, with the methods of its own class.
class Loud<V> extends Cell<V> {
  name(): string {
    return "loud";
  }
}
class Word extends Cell<string> {
  name(): string {
    return "word " + this.value;
  }
}
function ask<T, U>(cell: Cell<T>, other: Cell<T>, items: T[], into: U[]): string {
  crosses(items[9], into);
  cell.value = items[0];
  return `${cell.name()} ${cell === other} ${cell instanceof Word}`;
}
const loud = new Loud("a");
const word = new Word("a");
console.log(ask(loud, words, ["x"], [1]), loud.value);
console.log(ask(word, word, ["x"], [1]), word.value);

// An object that holds its own kind, walked through an optional property.
class Link<V> {
  next: Link<V> | undefined;
  #reads = 0;
  constructor(private held: V) {}
  read(): V {
    this.#reads++;
    return this.held;
  }
  write(value: V): void {
    this.held = value;
  }
  get reads(): number {
    return this.#reads;
  }
}
function walk<T, U>(first: Link<T>, items: T[], into: U[]): number {
  crosses(items[9], into);
  let count = 0;
  for (let at: Link<T> | undefined = first; at; at = at.next) {
    at.write(items[0]);
    at.read();
    count++;
  }
  return count;
}
const one = new Link("a");
const two = new Link("b");
one.next = two;
console.log(walk(one, ["x"], [1]), one.read(), two.read(), one.reads, two.reads);

// A list of objects or of records is the caller's: one that the function adds is in it.
function all<T, U>(cells: Cell<T>[], boxes: Box<T>[], items: T[], into: U[]): number {
  crosses(items[9], into);
  for (const cell of cells) cell.value = items[0];
  cells.push(new Cell(items[0]));
  boxes.push({ value: items[0] });
  boxes[0].value = items[0];
  return cells.length + boxes.length;
}
const cells = [words];
const boxes = [box];
console.log(all(cells, boxes, ["q"], [1]), cells.length, cells[1].get(), cells[0] === words);
console.log(boxes.length, boxes[1].value, box.value, boxes[0] === box, words.value);

// A missing element is stored in the object, also by a method of it.
function clear<T, U>(cell: Cell<T>, other: Cell<T>, items: T[], into: U[]): void {
  cell.value = items[items.length]!;
  other.set(items[items.length]!);
  crosses(cell.value, into);
}
const cleared = new Cell("a");
const reset = new Cell("b");
clear(cleared, reset, ["a"], [1]);
console.log(cleared.value === undefined, reset.value === undefined);
try {
  console.log(cleared.value.length);
} catch (error) {
  console.log(error instanceof TypeError);
}

// So is a list in a list, and one whose items may be missing.
function nest<T, U>(rows: Box<T>[][], some: (Cell<T> | undefined)[], items: T[], into: U[]): void {
  crosses(items[9], into);
  rows[0].push({ value: items[0] });
  rows.push([]);
  some.push(new Cell(items[0]), undefined);
  const first = some[0];
  if (first) first.value = items[0];
}
const row = [box];
const rows = [row];
const some: (Cell<string> | undefined)[] = [words, undefined];
nest(rows, some, ["r"], [1]);
console.log(rows.length, rows[0] === row, row.length, row[1].value, row[0] === box);
console.log(some.length, some[0] === words, words.value, some[2]?.value, some[3]);

// An object that nobody writes to, and a list of them.
class Pair<K, V> {
  constructor(public key: K, public value?: V) {}
  text(): string {
    return `${this.key}=${this.value}`;
  }
}
function pair<T, U>(pairs: Pair<string, T>[], items: T[], into: U[]): string {
  crosses(items[9], into);
  pairs.push(new Pair("n", items[0]));
  return pairs.map((held) => held.text()).join();
}
const pairs = [new Pair("a", 1), new Pair<string, number>("b")];
console.log(pair(pairs, [5], ["x"]), pairs.length, pairs[2].value! + 1, pairs[1].value);
