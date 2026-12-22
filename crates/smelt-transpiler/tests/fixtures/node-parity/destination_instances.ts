// A generic call whose result goes to a wider place is instantiated there: the
// object is built once, at the wider type, and every name of it sees a write of
// the other arm.
type Wide = number | string;
class Box<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  static of<U>(value: U): Box<U> { return new Box(value); }
  with<U>(value: U): Box<U> { return new Box(value); }
}
class Pair<T> {
  left: T; right: T;
  constructor(left: T, right: T) { this.left = left; this.right = right; }
}
class Both<A, B> { a: A; b: B; constructor(a: A, b: B) { this.a = a; this.b = b; } }
interface Holder { box: Box<Wide>; }
class Shelf { box: Box<Wide>; constructor() { this.box = boxed(8); } put(n: number): void { this.box = boxed(n); } }
function boxed<T>(value: T): Box<T> { return new Box(value); }
function pair<T>(left: T, right: T): Pair<T> { return new Pair(left, right); }
function both<A, B>(a: A, b: B): Both<A, B> { return new Both(a, b); }
function list<T>(value: T): T[] { return [value]; }
function maybe<T>(value: T, there: boolean): Box<T> | undefined { return there ? new Box(value) : undefined; }
function later<T>(value: T | undefined, other: T): Box<T> { return new Box(value === undefined ? other : value); }
function record<T>(key: string, value: T): Record<string, T> { return { [key]: value }; }
function table<K, V>(key: K, value: V): Map<K, V> { return new Map([[key, value]]); }
function capped<T extends number>(value: T, top: T): { value: T; over: boolean } { return { value, over: value > top }; }
function named<T extends number | string>(value: T): Box<T> { return new Box(value); }
function write(box: Box<Wide>): Wide { box.value = "arg"; return box.value; }
function returned(): Box<Wide> { return boxed(3); }
function declared(): Wide { const b: Box<Wide> = boxed(4); const same = b; same.value = "s"; return b.value; }
function chosen(yes: boolean): Wide { const b: Box<Wide> = yes ? boxed(1) : boxed("no"); b.value = b.value + "!"; return b.value; }
function fields(): Wide[] {
  const h: Holder = { box: boxed(5) }; const first = h.box; first.value = "f";
  const seen = h.box.value; h.box = boxed(6); return [seen, h.box.value];
}
function shelf(): Wide[] { const s = new Shelf(); const old = s.box; old.value = "x"; const a = s.box.value; s.put(9); return [a, old.value, s.box.value]; }
function pairs(): string { const p: Pair<Wide> = pair(3, 4); p.left = "l"; return `${p.left} ${p.right}`; }
function two(): string { const p: Both<Wide, boolean | undefined> = both(1, true); p.a = "a"; p.b = undefined; return `${p.a} ${p.b}`; }
function lists(): string { const xs: Wide[] = list(1); xs.push("x"); return xs.join(); }
function records(): string { const r: Record<string, Wide> = record("k", 1); r["j"] = "x"; return JSON.stringify(r); }
function tables(): string { const m: Map<string, Wide> = table("k", 1); m.set("j", "x"); return [...m.values()].join(); }
function direct(): Wide { const b: Box<Wide> = new Box(3); b.value = "d"; return b.value; }
function nested(): Wide { const b: Box<Box<Wide>> = boxed(boxed(3)); const inner = b.value; inner.value = "n"; return b.value.value; }
function optional(): Wide | undefined { const b: Box<number | undefined> = boxed(3); b.value = undefined; return b.value; }
function nullable(): Wide | null { const b: Box<number | null> = boxed(3); b.value = null; return b.value; }
function perhaps(): Wide | undefined { const b: Box<Wide> | undefined = maybe(3, true); if (b) { b.value = "m"; return b.value; } return undefined; }
function fallback(): Wide { const b: Box<Wide> = later(undefined, 7); const v = b.value; b.value = "z"; return `${v}${b.value}`; }
function methods(): Wide { const b: Box<Wide> = Box.of(1); const c: Box<Wide> = b.with(2); c.value = "c"; return `${b.value}${c.value}`; }
function within(): Wide { const f = (n: number): Box<Wide> => boxed(n); const b = f(2); b.value = "w"; return b.value; }
function bounded(): Wide { const b: Box<Wide> = named(3); b.value = "nm"; return b.value; }
function own(): number { const b = boxed(3); return b.value + 1; }
async function promised(): Promise<Box<Wide>> { return boxed(3); }
console.log(write(boxed(3)), returned().value, declared(), chosen(true), chosen(false));
console.log(fields(), shelf(), pairs(), two(), lists(), records(), tables());
console.log(direct(), nested(), optional(), nullable(), perhaps(), fallback(), methods(), within(), bounded(), own());
console.log(capped(3, 2), capped(1, 2).over);
promised().then((b) => { b.value = "p"; console.log(b.value); });
