type Src = number[] | Set<number>;
function* gen(): Generator<number, void, undefined> { yield 7; yield 8; }
function loop(v: Src): number { let n = 0; for (const x of v) n += x; return n; }
function copy(v: Src): number[] { return [...v]; }
function from(v: Src): string { return Array.from(v).join("/"); }
function mapped(v: Src): string { return Array.from(v, (x) => x * 2).join("/"); }
function asSet(v: Src): number { return new Set(v).size; }
function first(v: Src): number { const [a, b] = v; return a + b; }
function rest(v: Src): string { const [a, ...more] = v; return `${a}:${more.join()}`; }
function max(v: Src): number { return Math.max(...v); }
function early(v: Src): number { for (const x of v) { if (x > 1) return x; } return -1; }
function pairs(v: Map<string, number> | [string, number][]): string { const out: string[] = []; for (const [k, n] of v) out.push(k + n); return out.join(); }
function asMap(v: Map<string, number> | [string, number][]): number { return new Map(v).size; }
function words(v: string | string[]): string { let s = ""; for (const w of v) s += `<${w}>`; return s; }
function opt(e?: Iterable<number> | null): number { let s = 0; for (const n of e ?? []) s += n; return s + [...(e ?? [])].length + Array.from(e ?? []).length; }
function* chain(v: Src): Generator<number, void, undefined> { yield* v; yield 0; }
function either(c: boolean): number { let s = 0; for (const x of c ? new Set([1, 2]) : [10]) s += x; return s; }
function lists(v: number[] | string[]): string { let s = ""; for (const x of v) s += x; return s + v.length; }
for (const v of [[1, 2, 2], new Set([1, 2, 5])] as Src[]) console.log(loop(v), copy(v), from(v), mapped(v), asSet(v), first(v), rest(v), max(v), early(v), [...chain(v)]);
console.log(pairs([["a", 1]]), pairs(new Map([["b", 2]])), asMap([["a", 1], ["a", 2]]), asMap(new Map([["b", 2]])));
console.log(words("hé😀"), words(["ab", "c"]), opt(), opt(null), opt([1, 2]), opt(new Set([5])), opt(gen()), either(true), either(false), lists([1, 2]), lists(["x"]));
