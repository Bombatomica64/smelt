// `[a, b = 1, ...rest] = value` and `({ a, b: place } = value)`: assignments to places that
// already exist. Every part of the pattern counts, wherever the assignment stands.

function rest(xs: number[]): string {
  let a = 0;
  let r: number[] = [];
  [a, ...r] = xs;
  r.push(9);
  return `${a}|${r}|${xs}`;
}
console.log(rest([1, 2, 3]), rest([1]));

function fallback(xs: number[]): string {
  let a = 0;
  let d = 0;
  [a, d = 7] = xs;
  return `${a}|${d}`;
}
console.log(fallback([1, 2]), fallback([1]));

// A default may read what the pattern stored before it.
function chained(xs: number[]): string {
  let a = 0;
  let b = 0;
  let c = 0;
  [a, b = a + 1, c = b * 10] = xs;
  return `${a}|${b}|${c}`;
}
console.log(chained([1, 2]), chained([1]), chained([4, 5, 6]));

// It runs only where the value is absent.
let calls = 0;
function counted(): number {
  calls++;
  return 5;
}
function lazy(xs: number[]): number {
  let a = 0;
  [a = counted()] = xs;
  return a;
}
console.log(lazy([1]), calls, lazy([]), calls);

// `undefined` takes the default, `null` does not.
function absent(xs: (number | undefined)[]): string {
  let a = 0;
  let b: number | undefined;
  [a = 3, b] = xs;
  return `${a}|${b}`;
}
function nulls(xs: (string | null)[]): string {
  let a: string | null = "";
  [a = "d"] = xs;
  return `${a}`;
}
console.log(absent([undefined, 2]), absent([0]), nulls([null]), nulls([]), nulls(["x"]));

function nested(xs: number[][]): string {
  let a = 0;
  let b = 0;
  let r: number[][] = [];
  [[a, b = 4], ...r] = xs;
  return `${a}|${b}|${r.length}`;
}
console.log(nested([[1, 2], [3]]), nested([[1]]));

function tuples(): void {
  let a = 0;
  let s = "";
  let r: (string | boolean)[] = [];
  const t: [number, string, boolean] = [1, "x", true];
  [a, s] = t;
  console.log(a, s);
  [a, ...r] = t;
  console.log(a, r.length, r[1]);
  const o: [number, string?] = [4];
  [a, s = "none"] = o;
  console.log(a, s);
}
tuples();

// The places are any places: fields, elements, statics, private fields.
class Counter {
  static last = 1;
  value = 2;
  #hidden = 3;
  take(xs: number[]): string {
    [Counter.last, this.value, this.#hidden = 9] = xs;
    return `${Counter.last}|${this.value}|${this.#hidden}`;
  }
}
console.log(new Counter().take([7, 8]));
function places(): void {
  const p = { x: 0, rest: [] as number[], z: 0 };
  const l = [0, 0, 0];
  [p.x, p.z = 8, ...p.rest] = [1];
  console.log(p.x, p.z, p.rest.length);
  [p.x, p.z = 8, ...p.rest] = [1, 2, 3, 4];
  console.log(p.x, p.z, p.rest.join());
  let i = 0;
  [i, l[i] = 6] = [2];
  console.log(i, l.join());
}
places();

// Swaps, and patterns that store into the array they read.
function swaps(): void {
  const d = [3, 1, 2];
  const i = 0;
  const j = 1;
  [d[i], d[j]] = [d[j], d[i]];
  console.log(d.join());
  [d[0], d[1], d[2]] = d;
  console.log(d.join());
  [d[1], d[0]] = d;
  console.log(d.join());
  let x = 1;
  let y = 2;
  [x, y] = [y, x + y];
  console.log(x, y);
}
swaps();

function objects(): void {
  let a = 0;
  let b = 0;
  let c = "";
  const o: { a: number; b?: number; n: { c: string } } = { a: 1, n: { c: "q" } };
  ({ a, b = 5, n: { c } } = o);
  console.log(a, b, c);
  let others: { b?: number; n: { c: string } };
  ({ a, ...others } = o);
  console.log(others.n.c, Object.keys(others).join());
  const list: { a: number; b?: number }[] = [{ a: 1 }, { a: 2, b: 3 }];
  [{ a, b = 9 }] = list;
  console.log(a, b);
  [, { a, b = 9 }] = list;
  console.log(a, b);
}
objects();

// The assignment is an expression: its value is the whole right side.
function value(xs: number[]): string {
  let a = 0;
  let b = 0;
  const got = ([a, b] = xs);
  let m: number[];
  m = [b, a] = xs;
  return `${a}|${b}|${got === xs}|${got.length}|${m === xs}`;
}
console.log(value([1, 2, 3]));
function callbacks(): void {
  let a = 0;
  let b = 0;
  let r: number[] = [];
  [[1, 2], [3, 4]].forEach((p) => ([a, b] = p));
  console.log(a, b);
  [[1, 2], [3, 4, 5]].forEach((p) => { [a, ...r] = p; });
  console.log(a, r.join());
}
callbacks();

// Any iterable; only as many steps as the pattern has parts, then it is closed.
function* naturals(): Generator<number> {
  let i = 0;
  try {
    while (true) yield i++;
  } finally {
    console.log("closed");
  }
}
function iterables(): void {
  let a = 0;
  let b = 0;
  [a, , b] = naturals();
  console.log(a, b);
  let r: string[] = [];
  let k = "";
  [k, ...r] = new Set(["x", "y", "z"]);
  console.log(k, r.join());
  [k, k = "none"] = "a";
  console.log(k);
  let e: [string, number] = ["", 0];
  [e] = new Map([["p", 1]]);
  console.log(e[0], e[1]);
}
iterables();

// Loop heads.
function heads(): void {
  let a = 0;
  let b = 0;
  for ([a, b = 6] of [[1, 2], [3]]) console.log(a, b);
  for ([a, b] = [5, 8]; a < b; [a, b] = [a + 1, b]) console.log(a, b);
  let q = 0;
  for (q of [4, 5]) console.log(q);
  const o = { q: 0 };
  for (o.q of [4, 5]) console.log(o.q);
  let s = "";
  const rows: { a: number; s?: string }[] = [{ a: 1, s: "y" }, { a: 2 }];
  for ({ a, s = "z" } of rows) console.log(a, s);
}
heads();

// Module variables, stored from a function.
let first = 1;
let second = 2;
let others: number[] = [];
function swapped(): void {
  [first, second] = [second, first];
}
function stored(xs: number[]): void {
  [first, second = 7, ...others] = xs;
}
swapped();
console.log(first, second);
stored([5]);
console.log(first, second, others.length);
stored([5, 6, 7]);
console.log(first, second, others.join());

// Declarations read their value the same way.
function declared(xs: (string | null)[], o: { a?: string | null; b: number | null }): string {
  const [a = "d"] = xs;
  const { a: c = "e", b = 5 } = o;
  const [k, ...r] = new Set([1, 2, 3]);
  const [[key, value]] = new Map([["p", 4]]);
  return `${a} ${c} ${b} ${k} ${r} ${key} ${value}`;
}
console.log(declared([null], { a: null, b: null }), declared([], { b: 1 }), declared(["x"], { a: "y", b: 2 }));
function both(xs: (string | null | undefined)[]): string {
  const [a = "d"] = xs;
  let b: string | null = "";
  [b = "f"] = xs;
  return `${a} ${b}`;
}
console.log(both([null]), both([undefined]), both([]), both(["x"]));
