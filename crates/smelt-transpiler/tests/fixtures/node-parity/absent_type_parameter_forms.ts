// The same where `T` stays erased, in closures, through both absences and into a wider type.
type N = number | null; type U = number | undefined;
function both<T>(x: T | null | undefined, d: T): T { return x ?? d; }
console.log(both<N>(null, 1), both<N>(undefined, 1), both<U>(undefined, 1), both<U>(null, 1), both<number>(3, 1), both<string>(null, "d"));
function wide<T>(x: T | undefined): T | string { return x ?? "none"; }
console.log(wide<N>(null), wide<N>(undefined), wide<N>(4), wide<number>(undefined), wide("s"));
function bare<T>(x: T): T | string { return x ?? "none"; }
console.log(bare<N>(null), bare<U>(undefined), bare(4), bare("s"));
function chain<T>(a: T | undefined, b: T | undefined, c: T): T { return a ?? b ?? c; }
console.log(chain<N>(null, 2, 3), chain<N>(null, null, 3), chain<N>(null, undefined, 3), chain<number>(undefined, undefined, 3));
function all<T>(xs: (T | undefined)[], d: T): T[] { return xs.map((x) => x ?? d); }
console.log(all<N>([null, 1, undefined], 0), all<number>([undefined, 1], 0));
function later<T>(x: T | undefined, d: T): () => T { return () => x ?? d; }
console.log(later<N>(null, 5)(), later<number>(6, 5)());
function pass<T>(x: T | undefined, d: T): T { return inner(x, d); }
function inner<U>(x: U | undefined, d: U): U { return x ?? d; }
console.log(pass<N>(null, 7), pass<number>(undefined, 7), pass("a", "b"));
const picked: any = null;
console.log(pass(picked, 8), pass<any>(undefined, 9), both<any>(JSON.parse("null"), 10));
function put<T>(x: T | undefined, d: T): T { let v = x; v ??= d; return v; }
console.log(put<N>(null, 11), put<N>(undefined, 11), put<number>(1, 11));
const asValue: (x: N | undefined, d: N) => N = inner;
console.log(asValue(null, 12), [null, 3].map((x) => inner<N>(x, 13)));
function rec<T>(o: Record<string, T>, k: string, d: T): T { return o[k] ?? d; }
console.log(rec<N>({ a: null }, "a", 14), rec<N>({ a: null }, "b", 14), rec({ a: 1 }, "a", 14));
