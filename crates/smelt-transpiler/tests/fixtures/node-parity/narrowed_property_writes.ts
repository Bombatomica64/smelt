interface Wide { v: number | string }
// Compound writes and updates of a narrowed property.
function add(o: Wide): void { if (typeof o.v === "number") { o.v += 1; } }
function both(o: Wide): void { if (typeof o.v === "number") { o.v += 1; o.v++; } }
function sub(o: Wide): void { if (typeof o.v === "number") { o.v -= 1; } }
function mul(o: Wide): void { if (typeof o.v === "number") { o.v *= 3; } }
function div(o: Wide): void { if (typeof o.v === "number") { o.v /= 2; } }
function rem(o: Wide): void { if (typeof o.v === "number") { o.v %= 2; } }
function shl(o: Wide): void { if (typeof o.v === "number") { o.v <<= 2; } }
function bits(o: Wide): void { if (typeof o.v === "number") { o.v |= 8; o.v &= 12; o.v ^= 1; } }
function spelled(o: Wide): void { if (typeof o.v === "number") { o.v = o.v + 1; } }
function keyed(o: Wide): void { if (typeof o["v"] === "number") { o["v"] += 1; } }
for (const f of [add, both, sub, mul, div, rem, shl, bits, spelled, keyed]) {
  const n: Wide = { v: 3 }; f(n);
  const s: Wide = { v: "t" }; f(s);
  console.log(f.name, n.v, typeof n.v, s.v);
}
// The value of the write.
function post(o: Wide): number { if (typeof o.v === "number") { const was = o.v++; return was * 10; } return -1; }
function pre(o: Wide): number { if (typeof o.v === "number") { return ++o.v * 10; } return -1; }
function down(o: Wide): number { if (typeof o.v === "number") { return o.v-- + 100; } return -1; }
function predown(o: Wide): number { if (typeof o.v === "number") { const now = --o.v; return now + 100; } return -1; }
function sum(o: Wide): number { if (typeof o.v === "number") { const now = (o.v += 5); return now * 2; } return -1; }
function argument(o: Wide): string { if (typeof o.v === "number") { return [o.v++, o.v, ++o.v].join(); } return "-"; }
for (const f of [post, pre, down, predown, sum]) { const n: Wide = { v: 3 }; console.log(f.name, f(n), n.v, typeof n.v); }
const seen: Wide = { v: 3 }; console.log(argument(seen), seen.v);
// The arm that is the string, and the whole union.
function text(o: Wide): void { if (typeof o.v === "string") { o.v += 1; o.v += "x"; } }
function whole(o: Wide): void { o.v += "!"; }
for (const v of [3, "t"]) { const a: Wide = { v }; text(a); const b: Wide = { v }; whole(b); console.log(a.v, typeof a.v, b.v, typeof b.v); }
