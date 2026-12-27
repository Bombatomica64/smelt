// A type parameter given `(() => number) | null`: the absent value, a function, and both.
type F = () => number;
function eq<T>(a: T, b: T): boolean { return a === b; }
function tru<T>(x: T): string { return x ? "yes" : "no"; }
function typ<T>(x: T): string { return typeof x; }
function txt<T>(x: T): string { return JSON.stringify([x]); }
function must<T>(x: T | null | undefined): T { if (x == null) throw new Error("none"); return x; }
function thr<T>(x: T): string { try { must(x); return "there"; } catch (e) { return (e as Error).message; } }
class A<T> { x: T | undefined; d: T; constructor(x: T | undefined, d: T) { this.x = x; this.d = d; } get v(): T { return this.x ?? this.d; } }
const one: F = () => 1;
const two: F = () => 2;
console.log(eq<F | null>(null, null), eq<F | null>(one, one), eq<F | null>(one, two), eq<F | null>(one, null));
console.log(eq<F | undefined>(undefined, undefined), eq<F | undefined>(one, one));
console.log(tru<F | null>(null), tru<F | null>(one), tru<F | undefined>(undefined));
console.log(typ<F | null>(null), typ<F | null>(one), typ<F | undefined>(undefined));
console.log(txt<F | null>(null), txt<F | null>(one), txt<F | undefined>(undefined));
console.log(thr<F | null>(null), thr<F | null>(one), thr<F | undefined>(undefined));
const a = new A<F | null>(null, two).v;
const b = new A<F | null>(one, two).v;
const c = new A<F | undefined>(undefined, two).v;
console.log(a === null ? "null" : a(), b === null ? "null" : b(), c === undefined ? "undefined" : c());

// An object that asks whether its value is absent, seen at a wider argument
class Asked<T> { v: T; constructor(v: T) { this.v = v; } none(): boolean { return this.v == null; } }
const asked = new Asked<number | null>(3);
const askedWide: Asked<unknown> = asked;
console.log(askedWide.none(), askedWide.v, (asked as unknown) === askedWide);
asked.v = null;
console.log(askedWide.none(), asked.none());
