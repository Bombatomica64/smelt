// Properties whose type argument is absent itself, in functions that stay typed
// constructor arguments left out, and tests of an optional `T`.
interface Holder<T> { v?: T | null }
interface Slot<T> { v: T | null }
interface Maybe<T> { v?: T }
function text<T>(s: Slot<T>): string { return `${s.v}`; }
function word<T>(h: Holder<T>): string { return `${h.v}` + String(h.v); }
function kept<T>(h: Holder<T>, d: T): T { return h.v ?? d; }
function put<T>(h: Holder<T>, x: T): void { h.v = x; }
function clear<T>(h: Holder<T>): void { h.v = null; }
function drop<T>(h: Holder<T>): void { h.v = undefined; }
const h: Holder<number | null> = { v: 3 };
clear(h); console.log(h.v, h.v === null, h.v === undefined, word(h));
drop(h); console.log(h.v, h.v === null, h.v === undefined, word(h));
put(h, null); console.log(h.v, h.v === null, h.v === undefined, word(h), kept(h, 7));
put(h, 5); console.log(h.v, word(h), kept(h, 7));
const s: Slot<number | null> = { v: null };
const u: Slot<number | undefined> = { v: undefined };
const w: Slot<number | undefined> = { v: null };
console.log(s.v, u.v, w.v, u.v === undefined, w.v === null, text(s), text(u), text(w));
s.v = 4; u.v = null; w.v = undefined; console.log(s.v, u.v, w.v, u.v === null, w.v === undefined);
const m: Maybe<number | undefined> = {};
const n: Maybe<string | null> = { v: null };
console.log(m.v, n.v, n.v === null, m.v ?? 1, n.v ?? "d", n.v?.length);
n.v = "cat"; console.log(n.v.length, n.v?.length, JSON.stringify(n), JSON.stringify(s), JSON.stringify(h));
const many: Holder<string | null>[] = [{ v: "a" }, { v: null }, {}];
console.log(many.map((x) => x.v ?? "none").join(), many.map((x) => `${x.v}`).join());
const copy = { ...h }; copy.v = null; console.log(h.v, copy.v);
