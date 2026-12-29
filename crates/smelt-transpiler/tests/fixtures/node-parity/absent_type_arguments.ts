function h0<T>(xs: readonly T[]): T | null { return xs.length ? xs[0]! : null; }
function f0<T>(xs: readonly T[], d: T): T { return h0(xs) ?? d; }
function h1<T>(xs: readonly T[]): T | undefined { return xs[0]; }
function f1<T>(xs: readonly T[], d: T): T { return h1(xs) ?? d; }
function h2<T>(xs: readonly T[]): T | null { return xs.length ? xs[0]! : null; }
function f2<T>(xs: readonly T[], d: T): T { const v = h2(xs); return v === null ? d : v; }
function f3<T>(xs: readonly T[], d: T): T { const v = xs[0]; return v === undefined ? d : v; }
interface B4<T> { v?: T }
function f4<T>(xs: readonly T[], d: T): T { const b: B4<T> = { v: xs[0] }; return b.v ?? d; }
class C5<T> { v: T | null = null; set(x: T): this { this.v = x; return this; } or(d: T): T { return this.v ?? d; } }
function f5<T>(xs: readonly T[], d: T): T { return new C5<T>().set(xs[0]!).or(d); }
function f6<T>(xs: readonly T[], d: T): T { const m = new Map<string, T>(); m.set("a", xs[0]!); return m.get("a") ?? d; }
function f7<T>(xs: readonly T[], d: T): T { return xs.find(() => true) ?? d; }
function u8<T, R>(x: T | null, k: (x: T) => R): R | null { return x === null ? null : k(x); }
function f8<T>(xs: readonly T[], d: T): T { return u8(xs[0]!, (x) => x) ?? d; }
function g9<T>(x?: T | null): T | null { return x ?? null; }
function f9<T>(xs: readonly T[], d: T): T { return g9(xs[0]) ?? d; }
function f10<T>(d: T, x: T = d): T { return x; }
function f11<T>(xs: readonly T[], d: T): T { const c = [...xs]; return c.pop() ?? d; }
function f12<T>(xs: readonly T[], d: T): T { let v: T | undefined = xs[0]; v ??= d; return v; }
function f13<T>(xs: readonly T[], k: (x: T) => T | undefined, d: T): T { return k(xs[0]!) ?? d; }
function* g14<T>(xs: readonly T[]): Generator<T> { yield* xs; }
function f14<T>(xs: readonly T[], d: T): T { for (const x of g14(xs)) return x ?? d; return d; }
function f15<T>(xs: readonly T[], d: T): T { const g = (): T => xs[0] ?? d; return g(); }
console.log(f0<number>([3], (7)));
console.log(f1<number>([3], (7)));
console.log(f2<number>([3], (7)));
console.log(f3<number>([3], (7)));
console.log(f4<number>([3], (7)));
console.log(f5<number>([3], (7)));
console.log(f6<number>([3], (7)));
console.log(f7<number>([3], (7)));
console.log(f8<number>([3], (7)));
console.log(f9<number>([3], (7)));
console.log(f10<number>((7), (3)));
console.log(f11<number>([3], (7)));
console.log(f12<number>([3], (7)));
console.log(f13<number>([3], (x) => x, (7)));
console.log(f14<number>([3], (7)));
console.log(f15<number>([3], (7)));
console.log(f0<number | null>([null], (7)));
console.log(f1<number | null>([null], (7)));
console.log(f2<number | null>([null], (7)));
console.log(f3<number | null>([null], (7)));
console.log(f4<number | null>([null], (7)));
console.log(f5<number | null>([null], (7)));
console.log(f6<number | null>([null], (7)));
console.log(f7<number | null>([null], (7)));
console.log(f8<number | null>([null], (7)));
console.log(f9<number | null>([null], (7)));
console.log(f10<number | null>((7), (null)));
console.log(f11<number | null>([null], (7)));
console.log(f12<number | null>([null], (7)));
console.log(f13<number | null>([null], (x) => x, (7)));
console.log(f14<number | null>([null], (7)));
console.log(f15<number | null>([null], (7)));
console.log(f0<number | undefined>([undefined], (7)));
console.log(f1<number | undefined>([undefined], (7)));
console.log(f2<number | undefined>([undefined], (7)));
console.log(f3<number | undefined>([undefined], (7)));
console.log(f4<number | undefined>([undefined], (7)));
console.log(f5<number | undefined>([undefined], (7)));
console.log(f6<number | undefined>([undefined], (7)));
console.log(f7<number | undefined>([undefined], (7)));
console.log(f8<number | undefined>([undefined], (7)));
console.log(f9<number | undefined>([undefined], (7)));
console.log(f10<number | undefined>((7), (undefined)));
console.log(f11<number | undefined>([undefined], (7)));
console.log(f12<number | undefined>([undefined], (7)));
console.log(f13<number | undefined>([undefined], (x) => x, (7)));
console.log(f14<number | undefined>([undefined], (7)));
console.log(f15<number | undefined>([undefined], (7)));
console.log(f0<number | null | undefined>([null], (7)));
console.log(f1<number | null | undefined>([null], (7)));
console.log(f2<number | null | undefined>([null], (7)));
console.log(f3<number | null | undefined>([null], (7)));
console.log(f4<number | null | undefined>([null], (7)));
console.log(f5<number | null | undefined>([null], (7)));
console.log(f6<number | null | undefined>([null], (7)));
console.log(f7<number | null | undefined>([null], (7)));
console.log(f8<number | null | undefined>([null], (7)));
console.log(f9<number | null | undefined>([null], (7)));
console.log(f10<number | null | undefined>((7), (null)));
console.log(f11<number | null | undefined>([null], (7)));
console.log(f12<number | null | undefined>([null], (7)));
console.log(f13<number | null | undefined>([null], (x) => x, (7)));
console.log(f14<number | null | undefined>([null], (7)));
console.log(f15<number | null | undefined>([null], (7)));
console.log(f0<string | number | null>([null], (7)));
console.log(f1<string | number | null>([null], (7)));
console.log(f2<string | number | null>([null], (7)));
console.log(f3<string | number | null>([null], (7)));
console.log(f4<string | number | null>([null], (7)));
console.log(f5<string | number | null>([null], (7)));
console.log(f6<string | number | null>([null], (7)));
console.log(f7<string | number | null>([null], (7)));
console.log(f8<string | number | null>([null], (7)));
console.log(f9<string | number | null>([null], (7)));
console.log(f10<string | number | null>((7), (null)));
console.log(f11<string | number | null>([null], (7)));
console.log(f12<string | number | null>([null], (7)));
console.log(f13<string | number | null>([null], (x) => x, (7)));
console.log(f14<string | number | null>([null], (7)));
console.log(f15<string | number | null>([null], (7)));
console.log(f0<boolean | null>([null], (true)));
console.log(f1<boolean | null>([null], (true)));
console.log(f2<boolean | null>([null], (true)));
console.log(f3<boolean | null>([null], (true)));
console.log(f4<boolean | null>([null], (true)));
console.log(f5<boolean | null>([null], (true)));
console.log(f6<boolean | null>([null], (true)));
console.log(f7<boolean | null>([null], (true)));
console.log(f8<boolean | null>([null], (true)));
console.log(f9<boolean | null>([null], (true)));
console.log(f10<boolean | null>((true), (null)));
console.log(f11<boolean | null>([null], (true)));
console.log(f12<boolean | null>([null], (true)));
console.log(f13<boolean | null>([null], (x) => x, (true)));
console.log(f14<boolean | null>([null], (true)));
console.log(f15<boolean | null>([null], (true)));
function shown(value: { k: number } | number[] | [number, string] | null): string {
    return value === null ? "null" : JSON.stringify(value);
}
console.log(shown(f0<{ k: number } | null>([null], { k: 1 })), shown(f7<{ k: number } | null>([null], { k: 2 })));
console.log(shown(f0<number[] | null>([null], [1])), shown(f3<number[] | undefined>([undefined], [2]) ?? null));
console.log(shown(f0<[number, string] | null>([null], [1, "a"])), shown(f11<[number, string] | null>([[2, "b"]], [1, "a"])));
const called = f0<(() => number) | null>([null], () => 1);
console.log(called === null ? "null" : called());
// A `NonNullable<T>` result, and a class whose `T` a function gives erased.
console.log(shown(f8<number[] | undefined>([undefined], [3]) ?? null), shown(f5<number[] | undefined>([undefined], [4]) ?? null));
const stored = f5<(() => number) | null>([null], () => 2);
console.log(stored === null ? "null" : stored());
const mapped = f8<(() => number) | undefined>([undefined], () => 3);
console.log(mapped === undefined ? "undefined" : mapped());
// A literal in parentheses is the literal without them.
console.log(shown(f3<{ k: number } | null>([null], ({ k: 5 }))), shown(f10<{ k: number } | null>(({ k: 6 }), null)));
console.log(shown(f3<{ k: number } | null>([({ k: 7 })], (({ k: 8 })))));
// An element that is not there is the absent value where it is compared.
console.log(f3<string>([], "d"), f3<number>([], 7), f3<boolean>([], true), f3<{ k: number }>([], { k: 9 }).k);
// A fallback left out is `undefined`, whatever type the call states.
type Fallback = { a: number };
function fallbackOr<D>(value: unknown, fallback?: D): D {
  if (value === null) return fallback as D;
  return value as D;
}
const noNumber = fallbackOr<number>(null);
console.log(noNumber, typeof noNumber, noNumber === undefined, String(noNumber));
const noText = fallbackOr<string>(null);
console.log(noText, typeof noText, noText === undefined, String(noText));
const noRecord = fallbackOr<Fallback>(null);
console.log(noRecord, typeof noRecord, noRecord === undefined);
console.log(fallbackOr<number>(null, 4), fallbackOr<string>("k"), fallbackOr<Fallback>({ a: 1 }).a);
const noList = fallbackOr<number[]>(null);
console.log(noList, noList === undefined);
const noFlag = fallbackOr<boolean>(null);
console.log(noFlag, noFlag === undefined);
