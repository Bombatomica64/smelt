class C { n = 1; } function g(): void { const v = new C(); const w = v; const f = (a: number): number => { v.n = 5; return a; }; console.log(f(w.n), v.n); } g();
