// Methods, getters and closures of generic classes without a return annotation: each
// answers the type TypeScript inferred from its body, at the receiver's arguments.
type Row<T> = [T, number][];
type M<T> = Record<string, Row<T> | null>;
class Base<T> {
  rows: M<T> = {};
  add(k: string, v: T): void { this.rows[k] = [[v, 1]]; }
  protected build(): M<T> { return this.rows; }
}
const Export = class<T> extends Base<T> { all() { return this.build(); } };
class Named<T> extends Base<T> { all() { return this.build(); } }
const e = new Export<string>(); e.add("a", "x"); const m = e.all(); console.log(m["a"]?.[0][0].length);
const n = new Named<string>(); n.add("a", "xy"); const q = n.all(); console.log(q["a"]?.[0][0].length);
function inside(): number {
  const Local = class<T> extends Base<T> { all() { return this.build(); } };
  const l = new Local<string>(); l.add("a", "xyz"); const r = l.all(); return (r["a"] as Row<string>)[0][0].length;
}
console.log(inside());
class B2<T> { v: T[] = []; first() { return this.v[0]; } size() { return this.v.length; } pair() { return [this.v[0], 1] as [T, number]; } one(x: T) { return x; } }
function f<T>(x: T) { return [x]; }
const d = new B2<number>(); d.v.push(3); console.log(d.first(), d.size(), d.pair(), d.one(4), f(2));
class Stack<T> {
  items: T[] = [];
  get top() { return this.items[this.items.length - 1]; }
  static of<U>(x: U): Stack<U> { const s = new Stack<U>(); s.items.push(x); return s; }
  map<R>(f: (x: T) => R): Stack<R> { const s = new Stack<R>(); for (const i of this.items) s.items.push(f(i)); return s; }
  entries() { return this.items.map((x, i) => [i, x] as [number, T]); }
  find(f: (x: T) => boolean) { for (const i of this.items) if (f(i)) return i; return undefined; }
  async later() { return this.items; }
  self() { return this; }
  swap() { return { old: this.items, count: this.items.length }; }
}
const st = Stack.of(5); st.items.push(7);
console.log(st.top, st.map((x) => "n" + x).top, st.entries(), st.find((x) => x > 6), st.find((x) => x > 9), st.self().top, st.swap().old, st.swap().count);
class Sub extends Stack<string> { head() { return this.top; } all() { return this.entries(); } }
const sb = new Sub(); sb.items.push("q"); console.log(sb.head(), sb.all());
void st.later().then((x) => console.log("later", x));
type Entry<T> = [T, number][];
type Table<T> = Record<string, [Entry<T>, string[]] | [Entry<T>]>;
type Tables<T> = Record<string, [RegExp, Entry<T>[], Table<T>] | null>;
class Router<T> {
  tables: Tables<T> = {};
  add(name: string, item: T) { this.tables[name] = [/x/, [[[item, 1]]], { p: [[[item, 2]], ["q"]] }]; }
  build() { return this.tables; }
}
function exported(): string {
  const Exported = class<T> extends Router<T> { all() { return this.build(); } };
  const router = new Exported<string>(); router.add("a", "item");
  const all = router.all(); const table = all["a"];
  return table ? table[1][0][0][0] + table[2]["p"][0][0][0].length : "none";
}
console.log(exported());
class Either<T> { held: T | string = "none"; both() { return [this.held, "s"]; } one() { return this.held; } set(x: T) { this.held = x; } }
const ei = new Either<number>(); console.log(ei.one(), ei.both()); ei.set(4); console.log(ei.one(), ei.both());
class Annotated<T> {
  items: T[] = [];
  named(): [number, T][] { return this.items.map((x, i) => [i, x] as [number, T]); }
}
class AnnotatedSub extends Annotated<string> { all(): [number, string][] { return this.named(); } }
const ns = new AnnotatedSub(); ns.items.push("annotated"); console.log(ns.all());
class Chained<T> { held: T[] = []; keep = (x: T): Chained<T> => { this.held.push(x); return this; }; }
class ChainedSub extends Chained<string> { constructor() { super(); } }
const ch = new ChainedSub(); console.log(ch.keep("x") === ch, ch.keep("y").held, ch.held.length);
