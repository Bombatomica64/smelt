// "Missing", `undefined` and `null` stay three answers through a record seen as
// another record type.
interface Slot<T> { v?: T; }
interface Num { v?: number; }
interface Nul { v?: number | null; }
interface Both { v: number | undefined; }
function has<T>(o: Slot<T>, next: T): string { const before = "v" in o; o.v = next; return `${before} ${"v" in o}`; }
function clear<T>(o: Slot<T>, next: T): string { o.v = next; o.v = undefined; return `${"v" in o} ${o.v === undefined}`; }
function drop<T>(o: Slot<T>, next: T): string { o.v = next; delete o.v; return `${"v" in o} ${Object.keys(o).length}`; }
function kind<T>(o: Slot<T>, next: T): string { const was = o.v === undefined ? "missing" : o.v === null ? "null" : "value"; o.v = next; return was; }
const a: Num = {}; console.log(has(a, 1), a.v, "v" in a);
const b: Num = { v: 1 }; console.log(clear(b, 2), b.v, "v" in b, JSON.stringify(b), Object.keys(b).length);
const c: Num = { v: 1 }; console.log(drop(c, 2), c.v, "v" in c);
const d: Nul = { v: null }; console.log(kind(d, 2), d.v); 
const e: Nul = {}; console.log(kind(e, null), e.v, "v" in e);
const f: Nul = { v: 3 }; console.log(kind(f, null), f.v, kind(f, 4), f.v);
