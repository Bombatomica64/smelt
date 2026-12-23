// A generic record seen as another generic record, inside a generic function and out.
interface Box<T> { v: T }
interface Slot<T> { v?: T }
interface Any1 { v: unknown }
interface Pair<A> { v?: A; w: string }
function set<T>(o: Slot<T>, next: T): void { o.v = next; }
function wipe(o: Any1): void { o.v = "wiped"; }
function hold<T>(first: T, second: T): T { const it: Box<T> = { v: first }; set(it, second); return it.v; }
function seen<T>(first: T): string { const it: Box<T> = { v: first }; wipe(it); return JSON.stringify(it); }
function pairUp<A>(a: A, b: A): A | undefined { const p: Pair<A> = { v: a, w: "w" }; set(p, b); return p.v; }
function gone<T>(o: Slot<T>): boolean { o.v = undefined; return "v" in o; }
console.log(hold(1, 2), hold("a", "b"), seen(1), pairUp(3, 4), pairUp("x", "y"));
const b: Box<number> = { v: 1 }; set(b, 5); console.log(b.v, JSON.stringify(b));
wipe(b); console.log(JSON.stringify(b)); b.v = 6; console.log(b.v);
const c: Box<string> = { v: "c" }; console.log(gone(c), JSON.stringify(c)); c.v = "d"; console.log(c.v);
const q: Pair<number> = { v: 1, w: "w" }; set<number | string>(q, "z"); console.log(JSON.stringify(q)); q.v = 2; console.log(q.v);
