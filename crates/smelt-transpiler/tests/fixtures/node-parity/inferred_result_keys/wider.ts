// A value with more keys than its type, held by a result.
interface Small {
  a: number;
}
const wide = { a: 1, z: "z" };
function f() {
  const s: Small = wide;
  return { s, n: 1 };
}
console.log(f(), JSON.stringify(f()), Object.keys(f().s).join());
const g = [wide].map((w) => ({ w, n: 2 }));
console.log(g, g[0]!.w === wide);
g[0]!.w.a = 9;
console.log(wide.a);
const loose: Small[] = g.map((x) => ({ a: x.n, q: 5 }));
console.log(JSON.stringify(loose), loose, Object.keys(loose[0]!).join());
export {};
