// Arrays whose elements are of every kind, or not of the asserted one, read from an erased object.
interface Holder { xs: number[] }
class Box { constructor(public v: number) {} }
const show = (name: string, ...values: unknown[]): void => { console.log(name, JSON.stringify(values)); };
const run = (name: string, body: () => void): void => { try { body(); } catch (e) { console.log(name, "threw", (e as Error).name); } };

run("foreign", () => { const o: any = { xs: [1, "a"] }; const l: number[] = o.xs; l.push(5); show("foreign", o.xs.length); });
run("text-number", () => { const o: any = { xs: ["1"] }; const l: number[] = o.xs; l.push(5); show("text-number", o); });
run("null-item", () => { const o: any = { xs: [1, null] }; const l: (number | null)[] = o.xs; l.push(5); show("null-item", o); });
run("hole", () => { const o: any = { xs: [1, undefined] }; const l: number[] = o.xs; l.push(5); show("hole", o.xs.length, o.xs[2]); });
run("nan", () => { const o: any = { xs: [NaN, -0] }; const l: number[] = o.xs; l.push(5); show("nan", o.xs.length, o.xs[2]); });
run("extra-key", () => { const o: any = { xs: [{ xs: [1], more: true }] }; const l: Holder[] = o.xs; l.push({ xs: [2] }); show("extra-key", o); });
run("record-field", () => { const o: any = { hs: [{ xs: [1] }] }; const hs: Holder[] = o.hs; hs[0].xs.push(2); hs.push({ xs: [3] }); show("record-field", o, hs); });
run("record-list", () => { const o: any = { h: { xs: [1] } }; const h: Holder = o.h; const l = h.xs; l.push(2); show("record-list", o, h); });
function take<T>(o: any, item: T): T[] { const l: T[] = o.xs; l.push(item); return l; }
run("generic", () => { const o: any = { xs: [1] }; const l = take<number>(o, 2); l.push(3); show("generic", o, l); });
run("generic-text", () => { const o: any = { xs: ["a"] }; const l = take(o, "b"); l.push("c"); show("generic-text", o, l); });
run("functions", () => { const o: any = { fs: [(n: number) => n + 1] }; const l: ((n: number) => number)[] = o.fs; l.push((n) => n * 2); console.log("functions", o.fs.length, o.fs[1](4)); });
run("dates", () => { const o: any = { ds: [new Date(0)] }; const l: Date[] = o.ds; l.push(new Date(1000)); show("dates", o); });
run("patterns", () => { const o: any = { rs: [/a/] }; const l: RegExp[] = o.rs; l.push(/b/); console.log("patterns", o.rs.length, o.rs[1].test("b")); });
run("sets", () => { const o: any = { ss: [new Set([1])] }; const l: Set<number>[] = o.ss; l.push(new Set([2])); console.log("sets", o.ss.length, o.ss[1].has(2)); });
run("maps", () => { const o: any = { ms: [new Map([["a", 1]])] }; const l: Map<string, number>[] = o.ms; l.push(new Map([["b", 2]])); console.log("maps", o.ms.length, o.ms[1].get("b")); });
run("bigints", () => { const o: any = { bs: [1n] }; const l: bigint[] = o.bs; l.push(2n); console.log("bigints", o.bs.length, String(o.bs[1])); });
run("symbols", () => { const s = Symbol("s"); const o: any = { ys: [s] }; const l: symbol[] = o.ys; l.push(s); console.log("symbols", o.ys.length, o.ys[1] === s); });
run("promises", () => { const o: any = { ps: [Promise.resolve(1)] }; const l: Promise<number>[] = o.ps; l.push(Promise.resolve(2)); console.log("promises", o.ps.length); });
run("errors", () => { const o: any = { es: [new Error("a")] }; const l: Error[] = o.es; l.push(new Error("b")); console.log("errors", o.es.length, o.es[1].message); });
run("bytes", () => { const o: any = { us: [new Uint8Array([1])] }; const l: Uint8Array[] = o.us; l.push(new Uint8Array([2])); console.log("bytes", o.us.length, o.us[1][0]); });
run("classes", () => { const o: any = { cs: [new Box(1)] }; const l: Box[] = o.cs; l.push(new Box(2)); show("classes", o); });
run("dictionaries", () => { const o: any = { ds: [{ a: 1 }] }; const l: Record<string, number>[] = o.ds; l.push({ b: 2 }); show("dictionaries", o); });
run("optional", () => { const o: any = {}; const l: number[] | undefined = o.xs; l?.push(1); show("optional", o, l === undefined); });
run("optional-there", () => { const o: any = { xs: [1] }; const l: number[] | undefined = o.xs; l?.push(2); show("optional-there", o); });
run("union-list", () => { const o: any = { xs: [1] }; const l: number[] | string = o.xs; if (typeof l !== "string") l.push(2); show("union-list", o); });
run("readonly", () => { const o: any = { xs: [1] }; const l: readonly number[] = o.xs; o.xs.push(2); show("readonly", l); });
// A value of another type stays in the array until typed code writes its slot; moved objects stay themselves.
run("foreign-kept", () => { const o: any = { xs: [3, "a", 1] }; const l: number[] = o.xs; l.push(5); show("foreign-kept", o); l[0] = 9; show("foreign-kept", o); l.pop(); show("foreign-kept", o); });
run("moved", () => { const o: any = { rows: [{ n: 1 }, { n: 2 }] }; const first = o.rows[0]; const l: { n: number }[] = o.rows; l.reverse(); show("moved", o.rows[1] === first); first.n = 7; show("moved", o); });
run("unmoved", () => { const o: any = { rows: [{ n: 1 }, { n: 2 }, { n: 3 }] }; const kept = o.rows[1]; const l: { n: number }[] = o.rows; l.pop(); show("unmoved", o.rows[1] === kept); l.shift(); show("unmoved", o.rows[0] === kept); l.unshift({ n: 4 }); l.splice(2, 0, { n: 5 }); show("unmoved", o.rows[1] === kept); kept.n = 7; show("unmoved", o, l); });
run("two-kinds", () => { const xs = [1]; const o: any = { xs }; const l: (number | null)[] = o.xs; l.push(null, 4); show("two-kinds", o, l, o.xs === xs); });
run("grid", () => { const rows = [[1], [2]]; const o: any = { rows }; o.rows[0].push(5); const l: number[] = o.rows[1]; l.push(6); show("grid", rows, o); });
run("sorted", () => { const o: any = { rows: [{ n: 3, s: "c" }, { n: 1, s: "a" }, { n: 2, s: "b" }] }; const [c, a, b] = o.rows; const l: { n: number; s: string }[] = o.rows; l.sort((p, q) => p.n - q.n); show("sorted", o.rows[0] === a, o.rows[1] === b, o.rows[2] === c); l[0] = { n: 9, s: "z" }; show("sorted", o.rows[0] === a, o); });
run("foreign-moved", () => { const o: any = { xs: [3, "a", 1] }; const l: number[] = o.xs; l.shift(); show("foreign-moved", o); l.reverse(); show("foreign-moved", o); });
