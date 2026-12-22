// An object built at an erased type argument and narrowed to a known one
// stays the same object: writes through either handle reach it.

class Box<T> {
  v: T;
  n: number;
  constructor(v: T, n: number = 1) {
    this.v = v;
    this.n = n;
  }
  get(): T {
    return this.v;
  }
}

interface Mk {
  (k: "n", x: number): Box<number>;
  (k: "s", x: string): Box<string>;
  (k: string, x: unknown): Box<unknown>;
}

// Builds a `Box<unknown>` whatever overload is called.
const mk: Mk = ((k: string, x: unknown) => new Box(x)) as Mk;

const a = mk("n", 4);
const l: Box<number>[] = [a, mk("n", 5)];
l[0].v = 7;
console.log(a.v, l[1].v, l[0] === a);

function wide(x: unknown): Box<unknown> {
  return new Box(x, 2);
}
const raw = wide(10);
const known = raw as Box<number>;
known.v = known.v + 1;
known.n = 3;
console.log(raw.v, raw.n, known.get() * 2);
