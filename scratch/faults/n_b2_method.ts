class C { n = 1; set(a: number): number { this.n = 5; return a; } } function g(): void { const v = new C(); const w = v; console.log(v.set(w.n), v.n, v.set(v.n)); } g();
