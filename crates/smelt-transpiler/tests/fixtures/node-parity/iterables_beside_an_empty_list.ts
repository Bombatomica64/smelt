// An optional iterable handed on with an empty list in its place.
export {};
class B<K, V> { m = new Map<K, V>(); constructor(e?: Iterable<[K, V]> | null) { if (e) for (const [k, v] of e) this.m.set(k, v); } }
class R<K, V> extends B<K, V> { constructor(e?: Iterable<[K, V]> | null) { super(e ?? []); } }
console.log(new R([["a", 1]]).m.size, new R().m.size);

function take<T>(xs?: Iterable<T> | null): number { let n = 0; if (xs) for (const x of xs) n++; return n; }
function f<T>(entries?: Iterable<T> | null): number { return take(entries ?? []); }
console.log(f(), f(null), f([1, 2]), f(new Set([5])));

// A generator that completes with a value of its own is one of the arms.
function* named(n: number): Generator<number, string> { for (let i = 0; i < n; i++) yield i; return "end"; }
function walk(v: Generator<number, string> | string[]): string { let text = ""; for (const x of v) text += x; return text + [...v].length; }
console.log(walk(named(3)), walk(["a", "b"]));
