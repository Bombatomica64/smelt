function g(): void { const v: Record<string, number> = { n: 1 }; const w = v; const f = (a: number): number => { v['n'] = 5; return a; }; console.log(f(w['n']!), v['n']); } g();
