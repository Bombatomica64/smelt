// Interfaces and classes given a function type stay one object with whatever they were made from.
type F = (n: number) => number;
interface Slot<T> { value: T; next: Slot<T> | null }
interface Named<T> extends Slot<T> { name: string }
interface NamedFn extends Slot<F> { tag: string }
class Box<T> { v: T; constructor(v: T) { this.v = v; } with(v: T): Box<T> { return new Box<T>(v); } }
class Pair<A, B> { a: A; b: B; constructor(a: A, b: B) { this.a = a; this.b = b; } swap(): Pair<B, A> { return new Pair<B, A>(this.b, this.a); } }
const dbl: F = (n) => n * 2;
const inc: F = (n) => n + 1;
const s: Slot<F> = { value: dbl, next: { value: inc, next: null } };
let sum = 0;
for (let at: Slot<F> | null = s; at !== null; at = at.next) sum += at.value(5);
console.log(sum);
const n: Named<F> = { value: inc, next: s, name: "n" };
console.log(n.name, n.value(1), n.next === s, n.next?.next?.value === inc);
const g: NamedFn = { value: dbl, next: null, tag: "g" };
const asSlot: Slot<F> = g;
asSlot.value = inc;
console.log(g.value(1), g.value === inc);
g.value = dbl;
console.log(asSlot.value(5), asSlot.value === dbl);
interface One<T> { only: T }
class Impl implements One<F> { only: F = dbl; }
const im = new Impl();
const io: One<F> = im;
io.only = inc;
console.log(im.only === inc, im.only(2));
const p = new Pair<F, string>(dbl, "x").swap();
console.log(p.a, p.b(4), p.b === dbl);
const m = new Map<string, Box<F>>([["d", new Box(dbl)]]);
m.set("i", new Box(inc));
console.log([...m].map(([k, b]) => k + b.v(3)).join(","), m.get("d")!.with(inc).v === inc);
const nested = new Box(new Box<F>(dbl));
nested.v.v = inc;
console.log(nested.v.v(1), new Box<{ f: F }>({ f: dbl }).v.f(6), new Box<[F, number]>([dbl, 3]).v[0](2));
const either = new Box<F | string>(dbl);
console.log(typeof either.v === "function" ? either.v(4) : either.v);
const later: Promise<Box<F>> = Promise.resolve(new Box(dbl));
later.then((b) => console.log(b.v(11), b.v === dbl));
const rec: Record<string, F> = { a: dbl };
const rb = new Box<Record<string, F>>(rec);
rec["b"] = inc;
console.log(Object.keys(rb.v).join(","), rb.v["b"](1), rb.v === rec);
const mp = new Map<string, F>([["a", dbl]]);
const mb = new Box(mp);
mb.v.set("b", inc);
console.log(mp.size, mp.get("b") === inc, mb.v === mp);
const st = new Set<F>([dbl]);
const sb = new Box<Set<F>>(st);
sb.v.add(inc).add(dbl);
console.log(st.size, sb.v.has(inc), sb.v === st, [...sb.v].map((f) => f(3)).join(","));
const anyMap: unknown = mp;
(anyMap as Map<string, F>).set("c", dbl);
console.log(mp.size, [...mp.keys()].join(","));
console.log(JSON.stringify(new Box<F | undefined>(dbl)), JSON.stringify(new Box<F | null>(null)));
class Ctor<T> { make: (() => T) | undefined; get(d: T): T { return this.make ? this.make() : d; } }
const c = new Ctor<F>();
console.log(c.get(inc)(1)); c.make = () => dbl; console.log(c.get(inc)(1));

// A union property of a record at a function type
interface UnionCell<T> { held: T | string }
function readUnion<T>(c: UnionCell<T>): T | string { return c.held; }
const four = (): number => 4;
const unionCell: UnionCell<() => number> = { held: four };
const heldFour = readUnion(unionCell);
console.log(heldFour === four, typeof heldFour === "string" ? heldFour : heldFour());
const gotFour: (() => number) | string = unionCell.held;
console.log(gotFour === four, typeof gotFour === "function" ? gotFour() : gotFour);
unionCell.held = "text";
console.log(readUnion(unionCell), unionCell.held);
{
  const loose: UnionCell<unknown> = unionCell;
  loose.held = four;
  const again: unknown = unionCell.held;
  console.log(again === four, readUnion(loose) === four);
}

// Containers of functions that come back from an untyped slot
type Say = (n: number) => string;
const sayOne: Say = (n) => "one" + n;
function table(o: unknown): Map<string, Say> { return o as Map<string, Say>; }
const says = new Map<string, Say>([["a", sayOne]]);
table(says).set("b", (n) => "two" + n);
console.log(says.size, says.get("b")?.(1), table(says).get("a") === sayOne, table(says) === says);
function bag(o: unknown): Set<Say> { return o as Set<Say>; }
const sayings = new Set<Say>([sayOne]);
bag(sayings).add((n) => "three" + n);
console.log(sayings.size, [...sayings].map((f) => f(2)).join(), bag(sayings).has(sayOne));
