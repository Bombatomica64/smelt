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
// Everything that hands out many values has a place for one that is `undefined`.
const mixed = (): any => { const o: any = { a: "1" }; o.b = undefined; o.c = "3"; return o; }; const counts = (): any => { const o: any = { a: 1 }; o.b = undefined; o.c = 4; return o; };
const query = (p: S): string => Object.entries(p).filter(([, v]) => v).map(([k, v]) => k + "=" + v).join("&"); const texts = (p: S): string[] => Object.values(p).filter(Boolean);
const looped = (p: S): string => { let out = ""; for (const [k, v] of Object.entries(p)) { if (!v) continue; out += k + v; } for (const v of Object.values(p)) if (v) out += v; return out; };
const numbers = (p: N): unknown[] => [Object.values(p).filter((v) => v > 0), Object.values(p).length, Object.values(p).some((v) => v > 3), Object.values(p).reduce((sum, v) => sum + (v || 0), 0), Math.max(...Object.values(p).map((v) => v || 0))];
const rebuilt = (p: S): unknown[] => { const { a, ...rest } = p; const again = Object.fromEntries(Object.entries(p).filter(([, v]) => v)), map = new Map(Object.entries(p)); return [a, rest, Object.keys(rest), again, map.size, [...map.keys()], map.get("a"), Object.entries(p).length, Object.entries(p).map(([k]) => k)]; };
console.log(query(mixed()), texts(mixed()), looped(mixed()), numbers(counts())); console.log(rebuilt(mixed())); console.log(query(s), texts(s), numbers(n));
const flags = (p: Record<string, boolean>): number => Object.entries(p).filter(([, v]) => v).length, both = (p: Record<string, string | number>): number => Object.values(p).filter((v) => v).length, either = (p: Record<string, string | undefined>): string[] => Object.entries(p).filter(([, v]) => v !== undefined).map(([k]) => k);
const on: any = { a: true }; on.b = undefined; console.log(flags(on), both(mixed()), either(mixed()));
export {};
