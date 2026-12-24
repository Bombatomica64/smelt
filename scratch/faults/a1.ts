function g(): number { const xs: number[] = []; class P { m(): number { xs.push(1); return xs.length; } } const p = new P(); p.m(); return p.m() + xs.length; }
console.log(g());
