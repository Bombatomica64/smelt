class C { f(a: number): number { const h = (): number => a; a = a + 1; return h(); } } console.log(new C().f(5));
