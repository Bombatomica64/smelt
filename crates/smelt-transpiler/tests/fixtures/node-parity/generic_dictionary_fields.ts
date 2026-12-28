class Reg<T> { [key: string]: T | number; size: number = 0; }
class Kid extends Reg<string> { own: number = 5 }
class Same extends Reg<number> { extra: number = 7 }
class Bag<T> { held: Record<string, T | number> = {}; size: number = 0; put(k: string, v: T): void { this.held[k] = v; } }
class Sack extends Bag<string> { own: number = 5 }
class Nums extends Bag<number> { extra: number = 7 }
function add(r: Reg<string>): void { r["added"] = "yes"; r["own"] = 9; delete r["gone"]; }
const k = new Kid(); k["gone"] = 1; k["a"] = "one"; add(k); console.log(JSON.stringify(k), k.own, "gone" in k);
const same = new Same(); same["q"] = 2; const q: number = same["q"]!; console.log(q + 1, JSON.stringify(same));
const s = new Sack(); const h = s.held; h["x"] = "1"; s.held["y"] = 2; s.put("z", "3"); console.log(JSON.stringify(s), Object.keys(h).join());
const fresh: Record<string, string | number> = { f: 1 }; s.held = fresh; fresh["late"] = "l"; s.put("w", "v"); console.log(JSON.stringify(s.held), JSON.stringify(fresh), s.held === fresh);
const n = new Nums(); n.put("one", 1); n.held["two"] = 2; let t = 0; for (const key in n.held) t += n.held[key]!; console.log(t, n.extra);
const b: Bag<string> = s; b.held["viaBase"] = 7; console.log(Object.keys(fresh).join(), s.held["viaBase"]);
const o: Sack | undefined = Math.random() < 2 ? s : undefined; const oh = o?.held; if (oh) oh["opt"] = "!"; console.log(fresh["opt"]);
