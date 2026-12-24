import type { int32 } from "bun";
class P { x: int32 = 3; y?: int32; z: int32 | null = null; t = "a"; }
interface R { row: int32; tag: string; more?: int32 }
interface Deep { r: R; list: int32[]; pair: [int32, string]; u: int32 | string; at?: Map<string, int32> }
interface Loose { row: int32; other?: unknown }
const p = new P();
console.log(p); p.y = 4; p.z = -1; console.log(p);
const r: R = { row: 5, tag: "q" };
console.log(r, [r], { r });
const nums: int32[] = [1, 22, 333, 4, 5, 6, 7, 8, 9, 10000];
console.log(nums, nums.map((n) => n), nums.slice(0, 3), nums.slice(0, 7));
const some: (int32 | undefined)[] = [1, undefined, 333, 4, 5, 6, 7, 8]; console.log(some, some.slice(2));
const m = new Map<string, int32>(); m.set("a", 1); m.set("b", 30);
const s = new Set<int32>([3, 1, 3]);
console.log(m, s, m.get("a"), s.has(3), m.has("z"));
const pair: [int32, string] = [7, "z"]; console.log(pair);
const d: Deep = { r, list: [1, 2], pair, u: 9, at: m };
console.log(d);
console.log(JSON.stringify(d.r), JSON.stringify(p), JSON.stringify(nums), JSON.stringify({ r, list: d.list, pair, u: d.u }), JSON.stringify([r], null, 2));
function show(a: int32, b: int32 | undefined, c: int32 | null, e: int32 | string, f: int32 | boolean): void {
  console.log(a, b, c, e, f);
  console.log(`${a} ${b} ${c} ${e} ${f}`, String(a), String(b), String(c), String(e), "" + a + b + c + e + f);
  console.log(typeof a, typeof b, typeof c, typeof e, Boolean(a), !a, !b, !!c, a ? 1 : 2, b ? 1 : 2, e ? 1 : 2);
  console.log(a.toString(), a.toFixed(2), a.toString(2), [a, a].join("-"), Number(a), Number(String(a)), BigInt(a), Math.max(a, 3));
  console.log(a === b, b === c, c == b, b === a, e === a, a === e, Object.is(a, b), Object.is(-0, a), b === 1, c !== 1, e === 1);
  console.log(isNaN(a), Number.isInteger(a), parseInt(String(a)), "abcdefghijklmnop".charAt(a), "abcdefghijklmnop"[a], [1, 2, 3].includes(a), ["x", "y"][a]);
}
show(12, 12, null, 6, true); show(0, undefined, 1, "s", 0); show(-5, -5, -5, -5, -5); show(1, 1, 1, 1, 1);
const rec: Record<string, int32> = { a: 1, b: 2 };
console.log(rec, Object.values(rec), Object.entries(rec)); rec["c"] = 3; console.log(rec.c, "a" in rec);
const byId: Record<number, string> = {}; byId[r.row] = "five"; console.log(byId, byId[r.row]);
const mixed: (int32 | string)[] = [3, "a", 10]; console.log(mixed, mixed.indexOf(10), mixed.includes(3), mixed.join());
console.log(nums.slice().sort(), nums.slice().sort((a, b) => b - a), nums.indexOf(333), nums.includes(4), nums.reduce((a, b) => a + b, 0));
console.log(structuredClone(d)); console.log(structuredClone(p)); console.log({ ...r, row: 12 }, [...nums].reverse());
const erased: unknown = r.row; console.log(erased, erased === r.row, typeof erased, [erased]);
function gen<T>(v: T): T { console.log(v, [v]); return v; }
console.log(gen<int32>(r.row), gen(r));
class Box<T> { constructor(public v: T) {} }
console.log(new Box<int32>(4), new Box<R>(r), new Box<int32 | undefined>(undefined));
const loose: Loose = { row: 3, other: [1, r.row] }; console.log(loose);
const keyed = new Map<R, int32>(); keyed.set(r, 1); console.log(keyed.get(r), keyed);
switch (r.row) { case 5: console.log("five"); break; default: console.log("no"); }
try { throw r.row; } catch (e) { console.log(e, String(e)); }
console.log(new Date(r.row).getTime(), "ab".repeat(r.row), "x".padStart(r.row, "-"), "a,b,c".split(",", r.row), new Array<number>(r.row).fill(1));
console.error(p);
