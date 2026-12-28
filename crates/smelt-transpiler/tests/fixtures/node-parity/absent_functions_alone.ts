// A type parameter given `(() => number) | null` where every call passes `null`.
type F = () => number;
function same<T>(a: T, b: T): boolean { return a === b; }
function yes<T>(x: T): string { return x ? "yes" : "no"; }
function kind<T>(x: T): string { return typeof x; }
function text<T>(x: T): string { return JSON.stringify([x]); }
function must<T>(x: T | null | undefined): T { if (x == null) throw new Error("none"); return x; }
function tried<T>(x: T): string { try { must(x); return "there"; } catch (e) { return (e as Error).message; } }
class Held<T> { x: T | undefined; d: T; constructor(x: T | undefined, d: T) { this.x = x; this.d = d; } get v(): T { return this.x ?? this.d; } }
console.log(same<F | null>(null, null), yes<F | null>(null), kind<F | null>(null));
console.log(text<F | null>(null), tried<F | null>(null), text<F | undefined>(undefined));
console.log(new Held<F | null>(null, null).v, [1].map(() => kind<F | null>(null)).join());
