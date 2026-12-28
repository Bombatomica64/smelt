interface Scores extends Record<string, number> { total: number }
const s: Scores = { total: 1, a: 2 }; s["b"] = 3; s.total += 4; console.log(s.a, s.b, s.total, Object.keys(s).join()); delete s["a"]; console.log("a" in s, Object.keys(s).length);
interface Base { [k: string]: number } interface More extends Base { x: number } const m: More = { x: 1, y: 2 }; m.z = 3; const b: Base = m; b.w = 4; b["x"] = 9; console.log(m.w, m.x, JSON.stringify(m));
