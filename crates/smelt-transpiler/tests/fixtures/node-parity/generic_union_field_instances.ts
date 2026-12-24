export {};
// Instances whose object a generic reader must share: a generic record, a Map, a Set, a dictionary, a function.
interface Box<T> { v: T }
interface Slot<T> { held: T | string; many: (T | string)[]; maybe?: T | string }
interface Pick<T> { one: T[] | Map<string, T> | string }
function put<U>(o: Box<U> | string, next: U): void { if (typeof o !== "string") o.v = next; }
function putAll<U>(o: (Box<U> | string)[], next: U): void { const f = o[0]; if (f !== undefined && typeof f !== "string") f.v = next; }
function enter<U>(o: Map<string, U> | string, next: U): void { if (typeof o !== "string") o.set("k", next); }
function add<U>(o: Set<U> | string, next: U): void { if (typeof o !== "string") o.add(next); }
function store<U>(o: Record<string, U> | string, next: U): void { if (typeof o !== "string") o.k = next; }
function call<U>(o: (() => U) | string, other: U): U { return typeof o === "string" ? other : o(); }
function swap<T>(s: Slot<T>, next: T): void { s.held = next; s.many[0] = next; s.maybe = next; }
const box: Box<number> = { v: 1 };
const b: Slot<Box<number>> = { held: box, many: [box], maybe: box };
if (typeof b.held !== "string") b.held.v = 2; console.log(box.v);
put(b.held, 3); console.log(box.v);
putAll(b.many, 4); console.log(box.v);
if (b.maybe !== undefined) put(b.maybe, 5); console.log(box.v, b.held === box);
const other: Box<number> = { v: 9 };
swap(b, other); put(b.held, 10); console.log(other.v, box.v, b.held === other, b.many[0] === other);
const m = new Map<string, number>([["k", 1]]);
const ms: Slot<Map<string, number>> = { held: m, many: [m] };
enter(ms.held, 2); console.log(m.get("k")); if (typeof ms.held !== "string") ms.held.set("z", 3); console.log(m.size);
const set = new Set<number>([1]);
const ss: Slot<Set<number>> = { held: set, many: [set] };
add(ss.held, 2); if (typeof ss.held !== "string") ss.held.add(3); console.log([...set].join());
const d: Record<string, number> = { k: 1 };
const ds: Slot<Record<string, number>> = { held: d, many: [d] };
store(ds.held, 2); if (typeof ds.held !== "string") ds.held.z = 3; console.log(JSON.stringify(d));
let n = 0; const f = (): number => ++n;
const fs: Slot<() => number> = { held: f, many: [f] };
console.log(call(fs.held, 0), call(fs.held, 0), fs.held === f, n);
const list = [1];
const p: Pick<number> = { one: list }, q: Pick<number> = { one: m };
if (typeof p.one !== "string" && !(p.one instanceof Map)) p.one.push(2);
if (q.one instanceof Map) q.one.set("w", 8);
console.log(list.join(), m.get("w"), JSON.stringify(b), JSON.stringify(p));
class Keep<T> { held: T | string; constructor(h: T | string) { this.held = h; } get(): T | string { return this.held; } set(next: T): void { this.held = next; } }
const k = new Keep<Box<number>>(box); const got = k.get(); if (typeof got !== "string") got.v = 77; put(k.held, box.v + 1); k.set(other); put(k.held, 6); console.log(box.v, other.v);
