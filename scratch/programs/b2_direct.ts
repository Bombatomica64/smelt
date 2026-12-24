interface One { n: number; s: string; k?: One } function g(): void { const v: One = { n: 1, s: 'a' }; const f = (a: number): number => { v.n = 5; return a; }; console.log(f(v.n), v.n); } g();
