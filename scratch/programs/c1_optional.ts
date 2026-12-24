function g(): void { const f = (a?: number): string => { const h = (): string => String(a); a = a === undefined ? 1 : undefined; return h(); }; console.log(f(5), f()); } g();
