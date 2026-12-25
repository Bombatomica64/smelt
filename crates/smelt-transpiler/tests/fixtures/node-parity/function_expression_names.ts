const f = function named(x: number): number { return x; };
const h = function (x: number): number { return x; };
let g = function other(x: number): number { return x; };
const rec = function fact(n: number): number { return n < 2 ? 1 : n * fact(n - 1); };
console.log(f.name, h.name, g.name, rec.name, rec(4), f(1));
function inside() { const k = function local(x: number) { return x; }; return k.name; }
console.log(inside());
const o = { m: function own() { return 1; } }; console.log(o.m.name);
