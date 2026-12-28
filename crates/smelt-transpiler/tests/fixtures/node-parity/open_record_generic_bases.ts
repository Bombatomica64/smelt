class Reg<T> { [key: string]: T | number; size: number = 0; }
class Kid extends Reg<string> { own: number = 5 }
const r = new Kid(); r["a"] = "one"; r["b"] = "two"; r.size = 2;
console.log(r["a"], r["own"], r.size, Object.keys(r).join(","), JSON.stringify(r));
class Mid<U> extends Reg<U[]> { mid: number = 1 }
class Leaf extends Mid<string> { leaf: number = 2 }
const l = new Leaf(); l["x"] = ["p", "q"]; l["y"] = 3; l["leaf"] = 4;
const x = l["x"]; console.log(typeof x === "object" ? x.join("+") : x, l["y"], l.leaf, l["mid"], Object.keys(l).join());
const m = new Mid<boolean>(); m["on"] = [true]; m["mid"] = 9; console.log(JSON.stringify(m), m.mid);
class Same extends Reg<number> { extra: number = 7 }
const s = new Same(); s["k"] = 1; s["extra"] = 8; let sum = 0; for (const k in s) sum += s[k]!; console.log(sum, s.extra, Object.keys(s).join());
class Pair<A, B> extends Reg<A | B> { tag: number = 0 }
const p = new Pair<string, boolean>(); p["s"] = "t"; p["b"] = true; p["tag"] = 3; console.log(p["s"], p["b"], p.tag, JSON.stringify(p));
function fill<T>(into: Reg<T>, value: T): void { into["filled"] = value; into["size"] = 6; }
const view: Reg<string> = r; view["late"] = "z"; delete view["a"]; console.log(r["late"], "a" in r, Object.values(r).join());
