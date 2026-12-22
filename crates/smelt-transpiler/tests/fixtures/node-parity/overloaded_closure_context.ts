// Closures written against an overloaded callable interface are typed by
// their own annotations and bodies, not by the interface's first overload.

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

// The implementation builds a `Box<unknown>` whatever overload is called.
const mk: Mk = ((k: string, x: unknown) => new Box(x)) as Mk;

const a = mk("n", 4);
console.log(a.v);
a.v = 9;
console.log(a.v, a.n);
const s = mk("s", "hi");
console.log(s.get().toUpperCase(), s.v.length);

class P {
  k: string = "p";
}
class Q extends P {
  k: string = "q";
}

interface G {
  (n: number): P;
  (n: string): Q;
  (n: number | string): P;
}

const g = ((n: number | string) => (typeof n === "string" ? new Q() : new P())) as G;
console.log(g("a").k, g(1).k);

// Branches returning different classes.
class Routes {
  kind: string;
  constructor(kind: string) {
    this.kind = kind;
  }
}
class Pair {
  first: string;
  constructor(first: string) {
    this.first = first;
  }
}
class Triple {
  names: string[];
  constructor(names: string[]) {
    this.names = names;
  }
}

type Handler = (input: string) => string;

interface Route {
  (a: Handler, b: Handler): Pair;
  (path: string, handler: Handler): Routes;
  (path: string, h1: Handler, h2: Handler, h3: Handler): Triple;
}

const route = ((first: string | Handler, ...rest: Handler[]) => {
  if (typeof first !== "string") return new Pair(first("x") + rest[0]("y"));
  if (rest.length === 3) return new Triple(rest.map((h) => h(first)));
  return new Routes(first + "=" + rest[0](first));
}) as Route;

const upper: Handler = (input) => input.toUpperCase();
const twice: Handler = (input) => input + input;
console.log(route("/a", upper).kind);
console.log(route(upper, twice).first);
console.log(route("/b", upper, twice, upper).names.join(","));
