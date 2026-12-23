// A record handed to a generic function's record parameter is the same object
// there: writes on either side are read on the other.
interface Slot<T> { v?: T }
interface Num { v?: number }
interface Pt { v: number; tag: string }
class Cell { v?: number = 1; label = 3; show(): string { return `${this.v}/${this.label}`; } }
class Words { v = "a"; }

function write<T>(o: { v?: T }, next: T): T | string { const old = o.v ?? "none"; o.v = next; return old; }
function named<T>(o: Slot<T>, next: T): T { const old = o.v ?? next; o.v = next; return old; }
function set<T>(o: Slot<T>, next: T): void { o.v = next; }
function erased<T>(o: Slot<T>, next: T): string { const both: any = next; o.v = next; return typeof both.length + String(o.v); }
function forward<T>(o: Slot<T>, next: T): string { return erased(o, next); }
function loose(o: { v?: unknown }): void { o.v = 8; }

// The same literal type, a named interface, a nested property, a class.
const box: { v?: number } = { v: 1 };
console.log(write(box, 2), box.v);
const n: Num = { v: 1 };
console.log(write(n, 2), n.v, named(n, 3), n.v);
const outer: { inner: Num } = { inner: { v: 1 } };
console.log(named(outer.inner, 2), outer.inner.v, write(outer.inner, 3), outer.inner.v);
const c = new Cell();
console.log(write(c, 2), c.v, c.show());
c.v = 9;
console.log(named(c, 3), c.show());
const words = new Words();
console.log(write(words, "b"), words.v);
const empty: Num = {};
console.log(write(empty, 4), empty.v, "v" in empty);

// A required property seen as an optional one.
const pt: Pt = { v: 1, tag: "t" };
set<number>(pt, 5);
console.log(pt.v, pt.tag);

// A function whose type parameter is erased, called directly and by another.
const a: Num = { v: 1 };
console.log(erased(a, 2), a.v, forward(a, 3), a.v);
const slot: Slot<number> = { v: 1 };
console.log(erased(slot, 9), slot.v, forward(slot, 4), slot.v);
const text: Slot<string> = {};
console.log(erased(text, "s"), text.v);
console.log(erased(pt, 6), pt.v);
loose(a);
console.log(a.v);

// A parameter kept after the call.
let held: { v?: number } | undefined;
function keep(o: { v?: number }): void { held = o; }
keep(c);
c.v = 11;
console.log(held!.v, held === c);
held!.v = 12;
console.log(c.v);
