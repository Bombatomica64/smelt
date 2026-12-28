interface M { [k: string]: number; first: number; second: number }
const m: M = { z: 1, second: 2, a: 3, first: 4, 7: 5 }; console.log(Object.keys(m).join(), JSON.stringify(m)); m["b"] = 6; m.first = 8; console.log(Object.entries(m).map(([k, v]) => k + v).join());
const { first, ...rest } = m; console.log(first, Object.keys(rest).join()); const c: M = { ...m, z: 0 }; console.log(c.z, m.z, c["b"], Object.keys(c).join()); for (const k in m) if (m[k] > 5) console.log(k);
