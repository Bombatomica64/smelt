// A place a test or an assignment narrowed, then changed through a second name:
// printing, `typeof`, `===`, text and a slot of the declared type read what is
// there now.
function wide(x: number | string): string { return typeof x; }

interface Plain { v: number | string }
interface Maybe { v?: number | string }
interface Slot<T> { v: T | string }
type Entries = Record<string, number | string>;

function property(o: Plain, p: Plain): void {
  if (typeof o.v !== "number") return;
  p.v = "s";
  console.log(o.v, typeof o.v, o.v === 1, String(o.v), `<${o.v}>`, wide(o.v));
  o.v = 1;
  p.v = "t";
  console.log(o.v, typeof o.v, o.v === 1, String(o.v), `<${o.v}>`, wide(o.v));
}
function optional(o: Maybe, p: Maybe): void {
  if (typeof o.v !== "number") return;
  p.v = "s";
  console.log(o.v, typeof o.v, o.v === 1, String(o.v), `<${o.v}>`);
  o.v = 1;
  p.v = "t";
  console.log(o.v, typeof o.v, o.v === 1, String(o.v), `<${o.v}>`);
}
function generic(o: Slot<number>, p: Slot<number>): void {
  if (typeof o.v !== "number") return;
  p.v = "s";
  console.log(o.v, typeof o.v, o.v === 1, String(o.v), `<${o.v}>`, wide(o.v));
  o.v = 1;
  p.v = "t";
  console.log(o.v, typeof o.v, o.v === 1, String(o.v), `<${o.v}>`, wide(o.v));
}
function listed(o: (number | string)[], p: (number | string)[]): void {
  if (typeof o[0] !== "number") return;
  p[0] = "s";
  console.log(o[0], typeof o[0], o[0] === 1, String(o[0]), `<${o[0]}>`, wide(o[0]));
  o[0] = 1;
  p[0] = "t";
  console.log(o[0], typeof o[0], o[0] === 1, String(o[0]), `<${o[0]}>`, wide(o[0]));
}
function entry(o: Entries, p: Entries): void {
  if (typeof o["k"] !== "number") return;
  p["k"] = "s";
  console.log(o["k"], typeof o["k"], o["k"] === 1, String(o["k"]), `<${o["k"]}>`, wide(o["k"]));
  o["k"] = 1;
  p["k"] = "t";
  console.log(o["k"], typeof o["k"], o["k"] === 1, String(o["k"]), `<${o["k"]}>`, wide(o["k"]));
}
class Hidden {
  #v: number | string;
  constructor(v: number | string) { this.#v = v; }
  put(v: number | string): void { this.#v = v; }
  show(p: Hidden): void {
    if (typeof this.#v !== "number") return;
    p.put("s");
    console.log(this.#v, typeof this.#v, this.#v === 1, String(this.#v), `<${this.#v}>`, wide(this.#v));
    this.#v = 1;
    p.put("t");
    console.log(this.#v, typeof this.#v, this.#v === 1, String(this.#v), `<${this.#v}>`, wide(this.#v));
  }
}

{ const a: Plain = { v: 1 }; property(a, a); property({ v: 1 }, a); }
{ const a: Maybe = { v: 1 }; optional(a, a); optional({ v: 1 }, a); }
{ const a: Slot<number> = { v: 1 }; generic(a, a); generic({ v: 1 }, a); }
{ const a: (number | string)[] = [1]; listed(a, a); listed([1], a); }
{ const a: Entries = { k: 1 }; entry(a, a); entry({ k: 1 }, a); }
{ const a = new Hidden(1); a.show(a); new Hidden(1).show(a); }

// Nothing changed it: the read has the tested type.
function add(o: (number | string)[], d: Entries, m: Maybe): void {
  if (typeof o[0] === "number") console.log(o[0] + 1, o[0] * 2);
  if (typeof d["k"] === "number") console.log(d["k"] + 1, d["k"].toFixed(1));
  if (typeof m.v === "number") console.log(m.v + 1);
}
add([1], { k: 1 }, { v: 1 });

// A read no test narrowed keeps what it is declared with, where the receiver is
// a union too: a key that is missing stays `undefined`.
function looked(t: Record<string, number> | Record<string, string>, k: string): string { const x = t[k]; return `${typeof x} ${x}`; }
console.log(looked({ a: 1 }, "a"), looked({ a: "t" }, "a"), looked({ a: "t" }, "b"));
interface Left { l: number }
interface Right { r: string }
class Either {
  #x: Left | Right | undefined;
  constructor(x?: Left | Right) { this.#x = x; }
  name(): string { if (this.#x && "l" in this.#x) return `left ${this.#x.l}`; return this.#x ? `right ${this.#x.r}` : "none"; }
}
console.log(new Either({ l: 1 }).name(), new Either({ r: "t" }).name(), new Either().name());
// The entry of a union of records, found through a union of tuples.
type Params = Record<string, string>;
type Places = Record<string, number>;
type Result<T> = [[T, Places][], string[]] | [[T, Params][]];
class Req<T> {
  #m: Result<T>;
  at = 0;
  constructor(m: Result<T>) { this.#m = m; }
  find(key: string): string | undefined { const k = this.#m[0][this.at]?.[1][key]; const v = this.#value(k); return v && v + "!"; }
  #value(k: any): string | undefined { return this.#m[1] ? this.#m[1][k as any] : k; }
}
const numbered = new Req<string>([[["h", { id: 0 }]], ["t"]]);
const named = new Req<string>([[["h", { id: "u" }]]]);
for (const r of [numbered, named]) console.log(r.find("id"), r.find("none"));
function first(m: [string, Params][] | [string, Places][], k: string): string { const x = m[0]?.[1][k]; return `${typeof x} ${x}`; }
console.log(first([["h", { id: 0 }]], "id"), first([["h", { id: "u" }]], "no"), first([], "no"));
