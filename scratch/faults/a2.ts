function g(): number { let n = 1; class P { m(): number { n += 1; return n; } } const p = new P(); p.m(); return p.m() + n; }
console.log(g());
