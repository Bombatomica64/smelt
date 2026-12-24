interface R { n: number; xs: number[] }
const r: R = { n: 5, xs: [3, 1, 2] }; const s = r;
console.log(s.xs.reduce((a, b) => { r.n += 1; return a + b; }, s.n), r.n);
