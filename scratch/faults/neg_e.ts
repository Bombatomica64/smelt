let u: unknown = 5; const m = new Map([["a", 2]]); const w = m.get("a"); if (w !== undefined) console.log(-w);
interface I { n?: number; k: number | string } const i: I = { n: 4, k: 6 }; if (i.n !== undefined) console.log(-i.n); if (typeof i.k === "number") console.log(-i.k);
console.log(-"3", -true, -new Date(5));
