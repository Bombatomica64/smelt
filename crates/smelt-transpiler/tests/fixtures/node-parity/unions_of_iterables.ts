function take(xs: Iterable<number>): string { const seen: number[] = []; for (const x of xs) seen.push(x); return seen.join("+"); }
function twice(xs: Iterable<number>): string { return `${take(xs)}|${take(xs)}`; }
function kept(entries?: Iterable<number> | null): string { const e = entries ?? []; return twice(e); }
function either(cond: boolean, set: Set<number>, list: number[]): string { return twice(cond ? set : list); }
function held(cond: boolean, set: Set<number>, list: number[]): string { const v = cond ? set : list; return twice(v); }
function declared(v: number[] | Set<number>): string { return twice(v); }
class Steps { private readonly n: number; constructor(n: number) { this.n = n; } *[Symbol.iterator](): Generator<number, void, undefined> { for (let i = 0; i < this.n; i++) yield i; } }
function ranged(v: Steps | number[] | Set<number>): string { return twice(v); }
function* gen(): Generator<number, void, undefined> { yield 7; yield 8; }
function once(v: number[] | Generator<number, void, undefined>): string { return twice(v); }
function spread(v: number[] | Set<number>): number { return [...v].length + Math.max(...v); }
function mixed(v: string[] | Set<number>): string { const out: string[] = []; const xs: Iterable<string | number> = v; for (const x of xs) out.push(typeof x === "string" ? x : `#${x}`); return out.join(); }
function walk(v: number[] | Set<number>): number { let n = 0; for (const x of v) n += x; return n; }
function chars(v: string | string[]): string { const out: string[] = []; const it: Iterable<string> = v; for (const c of it) out.push(c); return out.join("-"); }
console.log(kept(), kept(null), kept([1, 2]), kept(new Set([5])));
console.log(either(true, new Set([1, 2]), [3]), either(false, new Set([1]), [3, 4]));
console.log(held(true, new Set([1, 2]), [3]), held(false, new Set([1]), [3, 4]));
console.log(declared([1]), declared(new Set([2, 3])));
console.log(ranged(new Steps(3)), ranged([9]), ranged(new Set([4])));
console.log(once([1]), once(gen()));
console.log(spread([1, 5]), spread(new Set([2, 3, 4])));
console.log(mixed(["a", "b"]), mixed(new Set([1, 2])));
console.log(walk([1, 2]), walk(new Set([3])));
console.log(chars("añ😀"), chars(["xy", "z"]));
const live = [1]; const view: Iterable<number> = Math.random() < 2 ? live : new Set([0]); live.push(2); console.log(take(view));
