function g(): void { const f = <T>(a: T, n: T): T => { const h = (): T => a; a = n; return h(); }; console.log(f(5, 6), f('a', 'b')); } g();
