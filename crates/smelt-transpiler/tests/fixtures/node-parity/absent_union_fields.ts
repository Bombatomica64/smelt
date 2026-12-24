// A field that some arms of a union store absent: `null` and `undefined` stay apart.
type A = { k: "a"; v?: string } | { k: "b"; v: null };
function readA(x: A): string { const v = x.v; return v === null ? "null" : v === undefined ? "undefined" : "s" + v; }
const a1: A = { k: "a", v: "t" }, a2: A = { k: "a" }, a3: A = { k: "b", v: null };
console.log("A", readA(a1), readA(a2), readA(a3));
type B = { k: "a"; v: undefined } | { k: "b"; v: null };
function readB(x: B): string { const v = x.v; return v === null ? "null" : v === undefined ? "undefined" : "?"; }
const b1: B = { k: "a", v: undefined }, b2: B = { k: "b", v: null };
console.log("B", readB(b1), readB(b2));
type C = { k: "a"; v: number } | { k: "b"; v: null } | { k: "c"; v: undefined };
function readC(x: C): string { const v = x.v; return v === null ? "null" : v === undefined ? "undefined" : "n" + (v + 1); }
const c1: C = { k: "a", v: 1 }, c2: C = { k: "b", v: null }, c3: C = { k: "c", v: undefined };
console.log("C", readC(c1), readC(c2), readC(c3));
type D = { k: "a"; v: number | null } | { k: "b"; v: undefined };
function readD(x: D): string { const v = x.v; return v === null ? "null" : v === undefined ? "undefined" : "n" + (v + 1); }
const d1: D = { k: "a", v: 1 }, d2: D = { k: "a", v: null }, d3: D = { k: "b", v: undefined };
console.log("D", readD(d1), readD(d2), readD(d3));
type E = { k: "a"; v: number } | { k: "b"; v: null };
function readE(x: E): string { const v = x.v; return v === null ? "null" : v === undefined ? "undefined" : "n" + (v + 1); }
const e1: E = { k: "a", v: 1 }, e2: E = { k: "b", v: null };
console.log("E", readE(e1), readE(e2), JSON.stringify(e2.v));
type G = { k: "a"; v?: string } | { k: "b"; v: string | null } | { k: "c"; v: string };
function readG(x: G): string { const v = x.v; return v === null ? "null" : v === undefined ? "undefined" : "s" + v; }
const g1: G = { k: "a" }, g2: G = { k: "a", v: "t" }, g3: G = { k: "b", v: null }, g4: G = { k: "b", v: "u" }, g5: G = { k: "c", v: "w" };
console.log("G", readG(g1), readG(g2), readG(g3), readG(g4), readG(g5));
