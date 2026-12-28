// A class held as a value takes its arguments one by one or from a list.
class P { d: string; constructor(a: string, b: number | null = 2, ...r: string[]) { this.d = `${a} ${b} ${r.join("+")}`; } }
class Q extends P { constructor(...a: [string, number?]) { super(...a); } }
class R extends P {}
class S {
  n: number;
  constructor(...xs: number[]) { this.n = xs.length; }
  static from(...xs: number[]): S { const Self: any = S; return new Self(...xs); }
  static two(): S { const Self: any = S; return new Self(4, 5); }
}
const all: any[] = [P, Q, R];
for (const C of all) console.log(C.name, C.length, new C("m").d, new C("m", undefined).d, new C("m", 3, "x", "y").d);
const T: any = S;
console.log(new T().n, new T(1).n, new T(1, 2, 3).n, S.from(4, 5).n, S.from().n, S.two().n, T.length);
const args: unknown[] = ["z", 7, "k", "l"];
const Local: any = P;
const table: any = { P, inner: { R } };
console.log(new all[0](...args).d, new all[2](...args).d, new Local(...args).d, new Local("a", ...args.slice(1), "end").d);
console.log(new table.P(...args).d, new table.inner.R(...args).d, new table.inner.R("deep", 8).d, new (table.P as any)(...args).d);

// A plain function builds an object of its own, linked to its prototype.
function Point(this: any, x: number, y: number) { this.x = x; this.y = y; }
const Made: any = Point;
const at = [3, 4];
const point = new Made(...at);
console.log(point.x, point.y, point instanceof Made, new Made(1, 2).x);

function local(...given: unknown[]): string {
  const Held: any = given.length > 1 ? P : R;
  return new Held(...given).d;
}
console.log(local("one"), local("two", 5, "six"));

// The arguments run once, from left to right.
const seen: string[] = [];
const say = (what: string): string => { seen.push(what); return what; };
const list = (): number[] => { seen.push("list"); return [6]; };
console.log(new Local(say("a"), ...list(), say("b")).d, seen.join());

function named(): any { return class S { v = 1; }; }
function unnamed(): any { return class { v = 2; }; }
console.log(named().name, JSON.stringify(unnamed().name), new (named())().constructor.name, new (named())().v);
const twice = [named(), named()];
console.log(twice[0] === twice[1], twice[0].name, twice[0] === S);
