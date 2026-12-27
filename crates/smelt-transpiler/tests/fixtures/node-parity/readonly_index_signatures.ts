interface RO { readonly [k: string]: number }
const w: { [k: string]: number } = { a: 1 }; const r: RO = w; w.b = 2; console.log(r.b, Object.keys(r).length, r === w);
const f = Object.freeze({ a: 1 }) as RO; console.log(f.a);
