type M = { [k: string]: number; first: number }; const m: M = { z: 1, first: 4, a: 3 }; m["b"] = 6; m.first = 8; console.log(Object.keys(m).join(), m.first, m.b, m["first"]);
type S = { [k: symbol]: number; name: string }; const o = Symbol("o"); const s: S = { name: "n", [o]: 1 }; s[o] = 5; console.log(s[o], s.name, Object.keys(s).join());
type D = { [k: `data-${string}`]: string; id: number }; const d: D = { id: 1, "data-a": "x" }; d["data-b"] = "y"; console.log(d["data-a"], d["data-b"], d.id + 1, Object.keys(d).join());
type W = { [k: string]: string | number; count: number; name: string }; const w: W = { count: 1, name: "n", x: "y" }; w.count += 2; console.log(w.count.toFixed(1), w.name.toUpperCase(), w.x); const v: { count: number } = w; v.count = 50; console.log(w["count"], w.count);
