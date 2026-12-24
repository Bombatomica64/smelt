interface R { n: number; xs: number[] }
const r: R = { n: 0, xs: [3, 1, 2] }; const s = r;
const t = s.xs.sort((a, b) => { r.n += 1; return a - b; }); console.log(t.join(), r.n > 0);
