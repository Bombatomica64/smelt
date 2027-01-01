// One shape from several functions, and a record walked by its keys.
const pts = [1, 2, 3].map((i) => ({ x: i, y: i * i }));
pts[0]!.x = 9;
console.log(pts, JSON.stringify(pts), Object.values(pts[1]!).join());
function mk(i: number) {
  return { x: i, y: i };
}
const m = mk(2);
let sum = 0;
for (const k in m) sum += m[k as "x" | "y"];
console.log(sum, m);
(m as any).z = 1;
console.log(m, Object.keys(m).length);
const d: Record<string, number> = mk(4);
d["q"] = 1;
console.log(d, Object.keys(d).join());
export {};
