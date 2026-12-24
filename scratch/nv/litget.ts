interface S { size: number; n: number }
const o: S = { n: 1, get size() { return this.n * 2; } };
o.n = 3; console.log(o.size);
const l: { n: number } = o; l.n = 9; console.log(o.n, o.size);
export {};
