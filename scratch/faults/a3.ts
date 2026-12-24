function g(): number { const xs: number[] = [3]; class P { k = 1; m(): P { xs.push(1); return new P(); } } const p = new P(); return p.m().m().k + xs.length; }
console.log(g());
