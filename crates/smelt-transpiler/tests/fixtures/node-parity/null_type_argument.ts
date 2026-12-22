// A generic function or class observes the absent value its `T` holds: `null`
// at `number | null`, `undefined` at `number | undefined`, both at a type with
// both.

class Cell<T> {
  held: T;

  constructor(held: T) {
    this.held = held;
  }

  kind(): string {
    return this.held === undefined ? "u" : this.held === null ? "n" : "v";
  }

  text(): string {
    return String(this.held);
  }
}

// Declared here, outside any generic call: the same type as `new Cell(n)`.
function unwrap(cell: Cell<number | null>): string {
  return cell.kind() + cell.text();
}

function kind<T>(value: T): string {
  return value === undefined ? "u" : value === null ? "n" : "v";
}

function forwarded<T>(value: T): string {
  return kind(value) + kind([value][0]);
}

function celled<T>(value: T): Cell<T> {
  return new Cell(value);
}

function given<T>(value?: T): string {
  return value === undefined ? "u" : value === null ? "n" : "v";
}

function text<T>(value: T): string {
  return String(value);
}

function typed<T>(value: T): string {
  return typeof value;
}

function json<T>(value: T): string | undefined {
  return JSON.stringify(value);
}

function log<T>(value: T): void {
  console.log(value);
}

function logAll<T>(values: T[]): void {
  console.log(values);
}

function later<T>(value: T): () => string {
  return () => kind(value);
}

function run(n: number | null, u: number | undefined, both: number | null | undefined, list: (number | null)[]): void {
  console.log("kind", kind(n), kind(u), kind(both));
  console.log("forwarded", forwarded(n), forwarded(u), forwarded(both), later(n)(), later(u)());
  console.log("class", new Cell(n).kind(), new Cell(u).kind(), new Cell(both).kind(), new Cell(n).text());
  console.log("class type", unwrap(new Cell(n)), unwrap(celled(n)), celled(u).text());
  console.log("given", given(n), given(u), given(both), given<number | null>());
  console.log("text", text(n), text(u), text(both), text(list));
  console.log("typeof", typed(n), typed(u), typed(both));
  console.log("json", json(n), json(u), json(both), json(list));
  log(n);
  log(u);
  log(both);
  log(list);
  logAll([n]);
  logAll([u]);
}

run(null, undefined, null, [null, 1]);
run(1, 1, undefined, []);
