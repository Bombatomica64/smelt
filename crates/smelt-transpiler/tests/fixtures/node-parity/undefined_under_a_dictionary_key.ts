/** `undefined` stored under a key reads at the dictionary's type as a key that is not there. */
type S = Record<string, string>; type N = Record<string, number>;
const s: S = { a: "a", b: "b" }, u: any = s; u.a = undefined; u.z = undefined;
const forms = (d: S, k: string): unknown[] => { const { a = "def", b } = d; const { [k]: c = "key" } = d; const out: unknown[] = [d.a === undefined, d.a ?? "x", d.a ? "yes" : "no", d.a!, d[k], d[k] ?? "y", a, b, c, typeof d.a, d.a?.length, `${d.a}`, d.a == null, d["none"] === d.a]; if (d.a) out.push("in"); else out.push("out"); return out; };
console.log(forms(s, "a")); console.log(forms({ b: "b" }, "a"));
let joined = ""; for (const k of ["a", "b", "z", "q"]) joined += (d => d[k] ?? "-")(s); for (const k in s) joined += "," + k; console.log(joined, "a" in s, "z" in s, "q" in s, Object.keys(s), JSON.stringify(s), JSON.stringify([s]), s);
const n: N = { a: 1 }, m: any = n; m.a = undefined; m.c = undefined; console.log(n.a === undefined, n.a ?? 7, n.a! + 1, n["a"] ? 1 : 0, Object.keys(n).length, "a" in n);
n.a ??= 5; n.b ||= 6; n.c = (n.c ?? 0) + 1; console.log(n, m); m.d = undefined; n.d!++; console.log(Number.isNaN(n.d), Object.keys(n).join());
// The same object, untyped first, and one that no other name holds.
class Box { constructor(public d: S) {} } class Nums { constructor(public d: N) {} }
const raw: any = { a: undefined, b: "b" }, box = new Box(raw), nums = new Nums({ a: undefined, c: 3 } as any); console.log(box.d.a === undefined, box.d.a ?? "x", box.d.b, Object.keys(box.d).length, box.d, nums.d.a === undefined, nums.d.a ?? 1, nums.d.c, "a" in nums.d, nums.d);
try { if (s.a) console.log("no"); else console.log("else", s.a ?? "x"); } catch (e) { console.log("threw"); }
const maybe: Record<string, string | undefined> = { a: "a" }; (maybe as any).a = undefined; console.log(maybe.a ?? "x", Object.values(maybe), maybe);
const lists: Record<string, number[]> = { a: [1] }; (lists as any).a = undefined; console.log(lists.a === undefined, lists.a?.length ?? 0, (lists.a ?? [9])[0]); (lists.a ??= []).push(4); console.log(lists);
export {};
