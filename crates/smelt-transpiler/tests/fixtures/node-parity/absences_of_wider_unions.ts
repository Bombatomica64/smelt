// The same tests of type parameters, lists, maps, functions, fields, elements and results.
type U = Record<string, number> | object | null | undefined;
type P<T> = T | object | null | undefined;
type L = unknown[] | object | null | undefined;
type M = Map<string, number> | object | null | undefined;
type F = (() => number) | object | null | undefined;
type N = number | object | null | undefined;
type A = unknown[] | string | null | undefined;
type S = Set<unknown> | null | undefined;
type T3 = [unknown, number] | string | null | undefined;
const one = <T>(o: P<T>): string => (o == null ? "none" : "some") + (o != undefined ? "+" : "-") + (null != o ? "+" : "-");
const two = (o: L): string => (o == null ? "none" : "some") + (o != undefined ? "+" : "-");
const three = (o: M): string => (o == undefined ? "none" : "some") + (o === undefined) + (o === null);
const four = (o: F): string => (o == null ? "none" : typeof o);
const five = (o: N): string => (o == null ? "none" : typeof o) + (o === undefined) + (o === null);
const six = (o: A): string => (o == null ? "none" : String(o.length)) + (o === undefined) + (o === null);
const seven = (o: S): string => (o == null ? "none" : String(o.size)) + (o === undefined) + (o === null) + String(o?.has(1));
const eight = (o: T3): string => (o == null ? "none" : String(o.length)) + (o === undefined) + (o === null);
const absents = [undefined, null];
for (const a of absents) console.log(one(a), one<string>(a), one<number>(a), two(a), three(a), four(a), five(a), six(a), seven(a), eight(a));
console.log(one(""), one(0), one({}), two([]), two({}), three(new Map()), four(() => 1), four({}), five(0), five(NaN), six(""), six([]), seven(new Set<unknown>([1])), eight([1, 2]));
interface Box { held: U; list: U[]; by: Record<string, U>; opt?: U }
const box: Box = { held: undefined, list: [undefined, null, {}], by: { u: undefined, n: null, o: {} } };
console.log(box.held == null, box.opt == null, box.list.map((x) => x == null), box.list[7] == null, box.by["u"] == null, box.by["none"] == null, box.by["o"] == null, box.by["n"] != undefined);
box.held = null; box.opt = {}; console.log(box.held == null, box.opt == null, box.opt != null);
const make = (n: number): U => (n === 0 ? undefined : n === 1 ? null : { n });
console.log([0, 1, 2].map((n) => make(n) == null), [0, 1, 2].filter((n) => make(n) != null));
let count = 0; const next = (): U => { count++; return undefined; };
if (next() == null && next() != null) console.log("never"); console.log(count);
function opt(o?: Record<string, number> | object | null): string { if (o == null || Object.keys(o).length === 0) return "empty"; return Object.keys(o).join(); }
console.log(opt(), opt(null), opt(undefined), opt({}), opt({ a: 1 }));
function pick(o: U, f: (v: number) => boolean): string[] { if (o == null) return []; const r: string[] = []; for (const k of Object.keys(o)) { if (f((o as Record<string, number>)[k])) r.push(k); } return r; }
console.log(pick(undefined, () => true), pick(null, () => true), pick({ a: 1, b: 2 }, (v) => v > 1));
let w: U = null; let turns = 0; while (w == null) { turns++; w = turns === 1 ? undefined : {}; } console.log(turns);
const nothing: U = null; const u2: U = undefined; console.log(nothing == u2, u2 == nothing, nothing === u2, (u2 as any) == null, u2 == (null as any), u2 == void 0, nothing == void 0);
class Holder<T> { constructor(public v: T | object | null | undefined) {} empty(): boolean { return this.v == null; } }
console.log(new Holder<string>(undefined).empty(), new Holder<string>(null).empty(), new Holder<string>("").empty());
export {};
