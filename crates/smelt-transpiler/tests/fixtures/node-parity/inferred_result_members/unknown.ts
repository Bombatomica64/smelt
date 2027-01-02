// A property of type any, unknown or of several types.
function f(x: any, u: unknown) {
  return { x, u, n: 1 };
}
const r = f({ q: 1 }, "s");
console.log(r.x.q, r.u === "s", r.n + 1, JSON.stringify(r));
r.x.q = 2;
r.x = [1];
console.log(r);
const a = JSON.parse('[{"k":1},{"k":"2"}]').map((v: any) => ({ v: v.k, n: 1 }));
console.log(JSON.stringify(a));
const b = [1, "x", null].map((v) => ({ v, n: 1 }));
console.log(b, b[1]!.v, JSON.stringify(b));
export {};
