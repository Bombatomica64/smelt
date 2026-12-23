// A record seen as another record type is one object: identity, collections,
// and what reads the whole object.
interface Slot<T> { v?: T; }
interface Num { v?: number; }
class Cell { v?: number = 1; }
const seen = new Set<unknown>(); const at = new Map<unknown, string>();
function put<T>(o: Slot<T>, next: T): Slot<T> { o.v = next; seen.add(o); return o; }
function same<T>(o: Slot<T>, p: Slot<T>, next: T): boolean { o.v = next; return o === p; }
function tagged<T>(o: Slot<T>, next: T): void { o.v = next; at.set(o, "k"); }
const n: Num = { v: 1 }; const m: Num = { v: 1 }; const c = new Cell();
const back = put(n, 2); console.log(back === n, seen.has(n), seen.has(m), seen.size);
put(n, 3); console.log(seen.size, n.v, back.v);
console.log(same(n, n, 4), same(n, m, 5), same(c, c, 6), n.v, c.v);
tagged(n, 7); tagged(c, 8); console.log(at.get(n), at.get(c), at.get(m), at.size);
back.v = 9; console.log(n.v); n.v = 10; console.log(back.v);
const slots: Slot<number>[] = []; slots.push(n, back, m); console.log(slots.indexOf(back), slots.includes(m), slots[0] === slots[1]);

// Whole-object reads.
interface Two<T> { v?: T; w: string }
interface Full { v?: number; w: string; extra: boolean }
function through<T>(o: Two<T>): Two<T> { return o; }
function text<T>(o: Two<T>): string { return JSON.stringify(o); }
const full: Full = { v: 1, w: "w", extra: true };
const own: Two<number> = { v: 2, w: "s" };
const view: Two<number> = through<number>(full);
console.log(view === (full as Two<number>), text(full), text(own), JSON.stringify(view));
console.log(view, own);
const every: Two<number>[] = [own, view];
console.log(every.indexOf(view), every.includes(own), every.map((o) => o.v).join());
const kept = new Map<Two<number>, string>([[own, "s"], [view, "full"]]);
console.log(kept.get(view), kept.get(own), new Set([view, own, view]).size);
const spread = { ...view, w: "new" };
console.log(spread.v, spread.w, full.w);

// A class with a subclass, seen as a generic record: every instance is itself.
interface Held<T> { v: T }
class Base { v: number = 1; name(): string { return "base"; } }
class Sub extends Base { extra: number = 5; name(): string { return "sub"; } }
function swap<T>(o: Held<T>, next: T): T { const old = o.v; o.v = next; return old; }
function each(b: Base): void { console.log(swap(b, 7), b.v, b.name(), put(b, 8) === b, b.v); }
const sub = new Sub(); each(new Base()); each(sub);
const base: Base = sub; const held: Held<number> = base; held.v = 11;
console.log(sub.v, sub.extra, held === base, swap(sub, 12), held.v);
