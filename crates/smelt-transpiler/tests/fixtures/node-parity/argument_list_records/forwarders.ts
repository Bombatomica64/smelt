function wrapped<A extends unknown[]>(f: (...args: A) => string): (...args: A) => string { return (...args) => f(...args); }
function twice<A extends any[]>(f: (...args: A) => string): (...args: A) => string { const first = wrapped(f); return (...args) => first(...args); }
const pr = twice((n: number, s: string) => String(n * 2) + s);
console.log(pr(4, "x"));
export {};
