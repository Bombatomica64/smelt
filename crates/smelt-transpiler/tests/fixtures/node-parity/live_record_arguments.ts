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
console.log(named(empty, 4), empty.v, "v" in empty);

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

// A record of a generic function, handed on as a dictionary, whether its type is
// written in place, named or an interface.
interface Box<T> { v: T }
type Named<T> = { v: T };
function put<T>(items: Record<string, T>, value: T): void { items.v = value; }
function hold<T>(first: T, second: T): T { const it: { v: T } = { v: first }; put(it, second); return it.v; }
function holdNamed<T>(first: T, second: T): T { const it: Named<T> = { v: first }; put(it, second); return it.v; }
function holdBox<T>(first: T, second: T): T { const it: Box<T> = { v: first }; set(it, second); return it.v; }
console.log(hold(1, 2), hold("a", "b"), holdNamed(1, 2), holdNamed("a", "b"), holdBox(1, 2));
const other: Slot<number> = { v: 1 };
console.log(write(other, 2), other.v);

// Records and dictionaries of two lists, joined in one: each element is still
// the caller's object.
function join<T>(left: { v: T }[], right: Record<string, T>[]) { return [...left, ...right]; }
function joinBoxes<T>(left: Box<T>[], right: Record<string, T>[]): (Box<T> | Record<string, T>)[] { return [...left, ...right]; }
const leftItem = { v: 1 };
const leftBox: Box<number> = { v: 1 };
const rightItem: Record<string, number> = { v: 2 };
const joined = join([leftItem], [rightItem]);
joined[0].v = 5;
joined[1].v = 6;
console.log(leftItem.v, rightItem.v);
const joinedBoxes = joinBoxes([leftBox], [rightItem]);
joinedBoxes[0].v = 7;
joinedBoxes[1].v = 8;
console.log(leftBox.v, rightItem.v);

// A parameter kept after the call.
let held: { v?: number } | undefined;
function keep(o: { v?: number }): void { held = o; }
keep(c);
c.v = 11;
console.log(held!.v, held === c);
held!.v = 12;
console.log(c.v);
