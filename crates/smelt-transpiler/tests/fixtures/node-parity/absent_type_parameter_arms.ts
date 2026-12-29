// A union with a type parameter in an arm, `Set<T> | T | undefined`, where the
// parameter is itself `null` or `undefined` at the call: the value is one of
// `T`, and every question about an absent value finds it there.
function isU<T>(v: Set<T> | T | undefined, w: T): string { return v === undefined ? "undefined" : v === null ? "null" : v instanceof Set ? "set" : "value"; }
function isN<T>(v: T[] | T | null, w: T): string { return v === null ? "null" : v === undefined ? "undefined" : Array.isArray(v) ? "list" : "value"; }
function opt<T>(w: T, v?: Map<string, T> | T | null): string { return v === undefined ? "undefined" : v === null ? "null" : v instanceof Map ? "map" : "value"; }
function loose<T>(v: Set<T> | T | undefined, w: T): boolean { return v == null; }
function kind<T>(v: Set<T> | T | undefined, w: T): string { return typeof v; }
function back<T>(v: Set<T> | T | undefined, w: T): Set<T> | T | undefined { return v; }
function or<T>(v: Set<T> | T | undefined, d: T): Set<T> | T { return v ?? d; }
function truth<T>(v: Set<T> | T | undefined, w: T): boolean { return !v; }
function text<T>(v: Set<T> | T | undefined, w: T): string { return `${v}`; }
function negated<T>(v: Set<T> | T | undefined, w: T): boolean { if (v !== undefined) { return v !== null; } return false; }
const n = JSON.parse("null") as number | null;
const u = [1].find((x) => x > 5);
const nw: number | null = JSON.parse("8");
const uw = [1].find((x) => x > 0);
console.log(isU<number | null>(null, nw), isU<number | null>(n, nw), isU<number | null>(3, nw), isU<number>(undefined, 1), isU<number | null>(new Set([1, null]), nw), isU(n, nw));
console.log(isN<number | undefined>(undefined, uw), isN<number | undefined>(u, uw), isN<number>(null, 1), isN<number | undefined>([u], uw), isN(u, uw));
console.log(opt<number | undefined>(uw, u), opt<number | null>(nw, n), opt<number>(1), opt<number>(1, null), opt<number | null>(nw, 4));
console.log(loose<number | null>(n, nw), loose<number>(undefined, 1), loose<number | null>(0, nw));
console.log(kind<number | null>(n, nw), kind<number | null>(1, nw), kind<number>(undefined, 1));
console.log(back<number | null>(n, nw), back<number>(undefined, 1), or<number | null>(n, 7), or<number | null>(undefined, 7));
console.log(truth<number | null>(n, nw), truth(2, 1), text<number | null>(n, nw), text<number>(undefined, 1), negated<number | null>(n, nw), negated(2, 1));
function nullFirst<T>(v: Set<T> | T | undefined, w: T): string { return v === null ? "null" : v === undefined ? "undefined" : "value"; }
function onlyNull<T>(v: Set<T> | T | undefined, w: T): boolean { return v === null; }
function onlyUndefined<T>(v: T[] | T | null, w: T): boolean { return v === undefined; }
function present<T>(v: Set<T> | T | undefined, w: T): boolean { return v !== undefined; }
function both<T>(v: Set<T> | T | null | undefined, w: T): string { return v === null ? "null" : v === undefined ? "undefined" : "value"; }
function bare<T>(v: Set<T> | T, w: T): string { return v == null ? "absent" : "there"; }
function bareStrict<T>(v: Set<T> | T, w: T): boolean { return v === null; }
function guard<T>(v: Set<T> | T | undefined, w: T): string { return typeof v === "undefined" ? "u" : typeof v === "object" ? "o" : "other"; }
function byDefault<T>(w: T, v: T[] | T = w): T[] | T { return v; }
function orElse<T>(v: Set<T> | T | undefined, d: T): Set<T> | T { return v || d; }
function coalesceNull<T>(v: Set<T> | T | undefined, w: T): Set<T> | T | null { return v ?? null; }
function assign<T>(v: Set<T> | T | undefined, w: T): string { let held: Set<T> | T | undefined = undefined; held = v; return held === undefined ? "undefined" : "set"; }
function held<T>(w: T, ask: boolean): Set<T> | T | undefined { return ask ? w : undefined; }
function pass<T>(v: Set<T> | T | undefined, w: T): string { return nullFirst(v, w) + "/" + String(onlyNull<T>(v, w)); }
const nu = (n === null ? u : n) as number | null | undefined;
const mixed = JSON.parse("null") as string | number | null;
const setOrNull: Set<number | null> | number | null = n;
console.log(nullFirst<number | null>(n, nw), nullFirst<number | null>(undefined, nw), nullFirst<number | null>(4, nw), nullFirst<string | number | null>(mixed, "a"), nullFirst<number | null>(setOrNull, nw));
console.log(onlyNull<number | null>(n, nw), onlyNull<number | null>(undefined, nw), onlyNull<number | null>(null, nw), onlyUndefined<number | undefined>(u, uw), onlyUndefined<number | undefined>(null, uw), onlyUndefined<number | undefined>(uw, uw));
console.log(present<number | null>(n, nw), present<number | null>(undefined, nw));
console.log(both<number | null>(n, nw), both<number | null>(undefined, nw), both<number>(nu, 1), both<number>(2, 1));
console.log(bare<number | null>(n, nw), bare<number | null>(nw, nw), bare<number | undefined>(u, uw), bare<number | null>(null, nw), bareStrict<number | null>(n, nw), bareStrict<number | null>(3, nw), bareStrict<number | undefined>(u, uw));
console.log(guard<number | null>(n, nw), guard<number | null>(undefined, nw), guard<number | null>(3, nw), guard<string | null>("a", null));
console.log(byDefault<number | null>(5, n), byDefault<number | null>(5), byDefault<number | undefined>(5, u));
console.log(orElse<number | null>(n, 7), orElse<number | null>(0, 7), orElse<number | null>(3, 7), coalesceNull<number | undefined>(u, uw), coalesceNull<number | null>(4, nw));
console.log(assign<number | null>(n, nw), assign<number | null>(undefined, nw));
const kept = held<number | null>(n, true);
console.log(kept, kept === undefined, kept === null, held<number | null>(n, false), pass<number | null>(n, nw), pass<number | null>(undefined, nw));
export {};
