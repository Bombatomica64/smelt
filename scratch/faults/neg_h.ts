const it = new Set([1, 2]).values();
const r = it.next();
if (!r.done) console.log(~r.value);
interface Row { n?: number }
function f(row: Row): void { if (row.n !== undefined) console.log(~row.n, row.n ^ 3, row.n | 0, row.n << 1); }
f({ n: 4 });
const m = new Map([["a", 2]]).get("a");
if (m !== undefined) console.log(~m, m & 1);
if (!r.done) console.log(r.value ^ 3, r.value | 0, r.value >>> 1, 1 << r.value);
