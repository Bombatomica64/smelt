type P = [number, number];
const p: P = [1.5, 2];
const q = p;
q[0] = 2.5;
function f([a, b]: P): string { const [c, d] = p; return a.toFixed(1) + b.toFixed(1) + c.toFixed(1) + d.toFixed(0); }
console.log(f(p), p === q);
type E = [string, number];
const e: E = ["a", 1]; const g = e; g[1] = 3;
function h([k, v]: E): string { const [x, y] = e; return k.toUpperCase() + v.toFixed(1) + x + y.toFixed(1); }
console.log(h(e));
(e as unknown[]).length = 1;
try { const [a1, b1] = e; console.log(a1, String(b1)); } catch (err) { console.log((err as Error).name); }
