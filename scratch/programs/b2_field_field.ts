interface One { n: number; s: string; k?: One } function g(): void { const v: One = { n: 1, s: 'a' }; const w: One = v; w.n = v.n; v.n = w.n + 1; console.log(w.n); } g();
