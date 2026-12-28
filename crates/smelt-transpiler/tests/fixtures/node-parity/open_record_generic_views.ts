interface Reg<T> { [key: string]: T | number; size: number }
interface Kid extends Reg<string> { own: number }
const r: Kid = { size: 0, own: 5 }; r["a"] = "one"; r["own"] = 6; r["size"] = 2;
console.log(r["a"], r.own, r.size, Object.keys(r).join(","), JSON.stringify(r));
interface Mid<U> extends Reg<U[]> { mid: number }
interface Leaf extends Mid<string> { leaf: number }
const l: Leaf = { size: 1, mid: 2, leaf: 3 }; l["x"] = ["p", "q"]; l["y"] = 3; l["leaf"] = 4;
const x = l["x"]; console.log(typeof x === "object" ? x.join("+") : x, l.leaf, l["mid"], Object.keys(l).join());
interface Same extends Reg<number> { extra: number }
const s: Same = { size: 1, extra: 7 }; s["k"] = 1; s["extra"] = 8; let sum = 0; for (const k in s) sum += s[k]!; console.log(sum, s.extra);
interface Pair<A, B> extends Reg<A | B> { tag: number }
const p: Pair<string, boolean> = { size: 0, tag: 0 }; p["s"] = "t"; p["b"] = true; p["tag"] = 3; console.log(p["s"], p["b"], p.tag, JSON.stringify(p));
const view: Reg<string> = r; view["late"] = "z"; console.log(r["late"], Object.values(r).join());
interface Bag<T> { [key: string]: T | number; size: number }
interface Sack extends Bag<string> { own: number }
const sack: Sack = { size: 0, own: 5 }; const bag: Bag<string> = sack; bag.size = 9; bag["late"] = "z"; sack.size += 1; bag["own"] = 6;
console.log(sack.size, bag.size, sack.own, JSON.stringify(sack), JSON.stringify(bag));
interface P { [key: string]: string | number; size: number }
interface Q extends P { own: number }
const q: Q = { size: 0, own: 5 }; const w: P = q; w.size = 9; w["late"] = "z"; q.size += 1; w["own"] = 6;
console.log(q.size, w.size, q.own, JSON.stringify(q), JSON.stringify(w));
