// An entry or an item that a second name removed since a test found it: an operator
// that chooses by the value finds `undefined`.
type D = Record<string, number | string>; type L = (number | string)[];
type P = Record<string, number>;
const say = (name: string, run: () => string): void => { try { console.log(name, run()); } catch (e) { console.log(name, (e as Error).name); } };
const t = (x: number | string | undefined): string => `${typeof x} ${x}`;
function a1(d: D, e: D): string { if (typeof d["k"] !== "number") return "no"; delete e["k"]; return t(d["k"] ?? 7); }
function a2(d: D, e: D): string { if (typeof d["k"] !== "number") return "no"; delete e["k"]; return t(d["k"] || 7); }
function a3(d: D, e: D): string { if (typeof d["k"] !== "number") return "no"; e["k"] = "s"; return t(d["k"] ?? 7); }
function a4(d: D, e: D): string { if (typeof d["k"] !== "number") return "no"; delete e["k"]; return t(d["k"] ?? "dflt"); }
function a5(d: D, e: D): string { if (typeof d["k"] !== "number") return "no"; delete e["k"]; return `${d["k"] && 5}`; }
function a6(d: D, e: D): string { if (typeof d["k"] !== "number") return "no"; delete e["k"]; return `${typeof d["k"]} ${d["k"] === undefined} ${d["k"] ? 1 : 2} ${!d["k"]}`; }
function b1(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.length = 1; return t(d[1] ?? 7); }
function b2(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.length = 1; return t(d[1] || 7); }
function b3(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e.pop(); return t(d[1] ?? "dflt"); }
function b4(d: L, e: L): string { if (typeof d[1] !== "number") return "no"; e[1] = "s"; return t(d[1] ?? 7); }
function c1(d: P, e: P): string { if (!d["k"]) return "no"; delete e["k"]; return t(d["k"] ?? 7); }
function c2(d: P, e: P): string { if (!d["k"]) return "no"; delete e["k"]; return t(d["k"] || 7); }
function n1(d: D, e: D): string { delete e["k"]; return t(d["k"] ?? 7); }
function n2(d: L, e: L): string { e.length = 1; return t(d[1] ?? 7); }
for (const again of [true, false]) {
  for (const [name, run] of [["a1", a1], ["a2", a2], ["a3", a3], ["a4", a4], ["a5", a5], ["a6", a6], ["n1", n1]] as [string, (d: D, e: D) => string][]) {
    const d: D = { k: 1 }; say(name, () => run(d, again ? d : { k: 1 }));
  }
  for (const [name, run] of [["b1", b1], ["b2", b2], ["b3", b3], ["b4", b4], ["n2", n2]] as [string, (d: L, e: L) => string][]) {
    const d: L = [1, 2]; say(name, () => run(d, again ? d : [1, 2]));
  }
  const p: P = { k: 1 }; say("c1", () => c1(p, again ? p : { k: 1 })); p["k"] = 1; say("c2", () => c2(p, again ? p : { k: 1 }));
}
