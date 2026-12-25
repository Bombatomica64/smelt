// A list that gets shorter after a test found the item: `typeof`, `=== undefined`
// and a condition ask again, and find nothing.
class P { name = "x"; }
type L = (number | string)[];
function typeOf(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.length = 1; return typeof d[1]; }
function typeIs(d: L, e: L): boolean { if (typeof d[1] !== "number") return false; e.pop(); return typeof d[1] === "undefined"; }
function strict(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.length = 1; return `${d[1] === undefined} ${d[1] !== undefined} ${d[1] == null}`; }
function condition(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.length = 1; return `${d[1] ? "a" : "b"} ${!d[1]}`; }
function branch(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.length = 1; if (d[1]) { return "a"; } return "b"; }
function numbers(d: number[], e: number[]): string { if (!d[1]) return "no"; e.length = 1; return `${typeof d[1]} ${d[1] === undefined} ${d[1] ? "a" : "b"}`; }
function texts(d: string[], e: string[]): string { if (!d[1]) return "no"; e.length = 1; return `${typeof d[1]} ${d[1] === undefined} ${d[1] ? "a" : "b"}`; }
function objects(d: P[], e: P[]): string { if (!d[1]) return "no"; e.length = 1; return `${typeof d[1]} ${d[1] === undefined} ${d[1] ? "a" : "b"}`; }
function optional(d: (number | undefined)[], e: (number | undefined)[]): string { if (d[1] === undefined) return "no"; e.length = 1; return `${typeof d[1]} ${d[1] === undefined} ${d[1] ? "a" : "b"}`; }
function at(d: L, e: L, i: number): string { if (typeof d[i] !== "number") return "no"; e.length = i; return `${typeof d[i]} ${d[i] === undefined} ${d[i] ? "a" : "b"}`; }
function entries(d: Record<string, number | string>, e: Record<string, number | string>): string { if (typeof d["k"] !== "number") return "no"; delete e["k"]; return `${typeof d["k"]} ${d["k"] === undefined} ${d["k"] ? "a" : "b"}`; }
for (const again of [true, false]) {
  const l = (): [L, L] => { const d: L = [1, 2]; return [d, again ? d : [1, 2]]; };
  console.log(typeOf(...l()), typeIs(...l()), strict(...l()), condition(...l()), branch(...l()));
  const n = [1, 2]; const s = ["a", "b"]; const p = [new P(), new P()]; const o: (number | undefined)[] = [1, 2]; const a: L = [1, 2];
  const r: Record<string, number | string> = { k: 1 };
  console.log(numbers(n, again ? n : [1, 2]), "|", texts(s, again ? s : ["a", "b"]), "|", objects(p, again ? p : [new P(), new P()]));
  console.log(optional(o, again ? o : [1, 2]), "|", at(a, again ? a : [1, 2], 1), "|", entries(r, again ? r : { k: 1 }));
}
