const p: [number, number] = [1, 2];
function f(t: [number, number]): number { t[1] = 10; return t[0] + t[1]; }
function g(): number { p[0] = 50; return 1; }
p[0] = f(p);
console.log(p);
p[0] += g();
console.log(p);
const doubled = p.map((v, i, all) => { all[1] = 7; return v * 2 + i; });
console.log(doubled, p);
p.forEach((v, i) => { p[i as 0 | 1] = v + 1; });
console.log(p);
[p[0], p[1]] = [p[1], f(p)];
console.log(p);
const sum = p.reduce((acc, v) => { p[0] = 0; return acc + v; }, 0);
console.log(sum, p);
const i = 1;
console.log(p[1 - i], p[i]);
let k = 0;
p[k++] = p[k] + 1;
console.log(p, k);
