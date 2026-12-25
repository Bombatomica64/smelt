// A `T`, or an `unknown`, behind an optional property or a dictionary entry can
// itself be `null`, which is not the entry being absent.
interface Slot<T> { v?: T; }
function kind<T>(o: Slot<T>): string { return o.v === undefined ? "missing" : o.v === null ? "null" : "value"; }
function kind2<T>(v: T | undefined): string { return v === undefined ? "missing" : v === null ? "null" : "value"; }
function kind3<T>(v: T): string { if (v === undefined) return "missing"; return v === null ? "null" : "value"; }
const d: Slot<number | null> = { v: null }; console.log(kind(d), kind2<number | null>(null), kind3<number | null | undefined>(null));
function kind4<T>(r: Record<string, T>, k: string): string { return r[k] === undefined ? "missing" : r[k] === null ? "null" : "value"; }
function kind5<T>(r: Record<string, T>, k: string): boolean { return r[k] === null; }
function kind6<T>(o: Slot<T>): boolean { return o.v === null; }
function kind7<T>(o: { v: T }): string { return o.v === undefined ? "missing" : o.v === null ? "null" : "value"; }
console.log(kind4<number | null>({ a: null }, "a"), kind5<number | null>({ a: null }, "a"), kind6(d), kind6<number | null>({}), kind7<number | null | undefined>({ v: null }));
function kind8(r: Record<string, unknown>, k: string): string { return r[k] === undefined ? "missing" : r[k] === null ? "null" : "value"; }
function kind9<T>(r: Record<string, T | string>, k: string): string { return r[k] === null ? "null" : "value"; }
function kind10<T>(xs: Map<string, T>, k: string): boolean { return xs.get(k) === null; }
function kind11<T>(r: Record<string, T>, k: string): boolean { return r[k] !== null; }
console.log(kind8({ a: null }, "a"), kind8({}, "a"), kind9<number | null>({ a: null }, "a"), kind10(new Map<string, null>([["a", null]]), "a"), kind11<number | null>({ a: null }, "a"), kind11<number | null>({ }, "a"), kind5<number | null>({}, "a"));
