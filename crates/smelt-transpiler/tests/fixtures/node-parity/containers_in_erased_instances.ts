// A list handed to an instance that holds its class parameter as `unknown`: a field,
// a constructor argument, a literal. The instance has the caller's own list.
interface Box<V> { items: V[]; other: V }
class Crate<V> { held: V[]; constructor(held: V[]) { this.held = held; } }
function put<T>(b: Box<unknown>, xs: T[], more: T): number { b.items = xs; xs.push(more); return b.items.length; }
function make<T>(xs: T[], more: T): Box<unknown> { const b: Box<unknown> = { items: xs, other: 1 }; xs.push(more); return b; }
function crate<T>(xs: T[]): Crate<unknown> { return new Crate<unknown>(xs); }
function stash<T>(c: Crate<unknown>, xs: T[], more: T): void { c.held = xs; xs.push(more); }
const b: Box<unknown> = { items: [], other: 0 };
const l = [1, 2];
console.log(put(b, l, 3), l.length, b.items.length);
l.push(4); console.log(b.items.length, b.items === l);
b.items.push(5); console.log(l.join());
const m = make(l, 6); m.items.push(7); console.log(l.join(), m.items.length);
const c = crate(l); c.held.push(8); console.log(l.join(), c.held.length);
const s = ["a"]; stash(c, s, "b"); c.held.push("c"); console.log(s.join(), c.held.length);
function plain(xs: number[]): Crate<unknown> { return new Crate<unknown>(xs); }
const own = [1]; const p = plain(own); p.held.push(2); console.log(own.length, p.held === own);
class Cell<V> { v: V; constructor(v: V) { this.v = v; } }
class Shelf<V> { cell: Cell<V>; constructor(cell: Cell<V>) { this.cell = cell; } }
function shelve<T>(cell: Cell<T>): Shelf<unknown> { return new Shelf<unknown>(cell); }
const cell = new Cell(1); const sh = shelve(cell); sh.cell.v = 5; console.log(cell.v, sh.cell === cell);
class Bin<V> { kept: Set<V>; constructor(kept: Set<V>) { this.kept = kept; } }
class Rows<V> { kept: Map<string, V>; constructor(kept: Map<string, V>) { this.kept = kept; } }
function bin<T>(items: Set<T>, more: T): boolean { const s = new Bin<unknown>(items); items.add(more); return s.kept.size === items.size; }
function rows<T>(items: Map<string, T>, more: T): boolean { const s = new Rows<unknown>(items); items.set("z", more); return s.kept.size === items.size; }
function ownBin<T>(items: Set<T>, more: T): Bin<T> { const s = new Bin(items); s.kept.add(more); return s; }
console.log(bin(new Set([1]), 2), rows(new Map([["a", 1]]), 2));
const nums = new Set([1]); const o = ownBin(nums, 3); console.log(o.kept.size, nums.size, o.kept === nums);
