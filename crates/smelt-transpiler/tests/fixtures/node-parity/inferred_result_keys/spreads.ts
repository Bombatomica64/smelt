// Objects made with a spread, of a value with more keys than its type too.
interface P {
  id: string;
  n: number;
  o?: string;
}
const ps: P[] = [
  { id: "a", n: 1 },
  { id: "b", n: 2, o: "o" },
];
const wide = { id: "w", n: 3, z: "extra" };
ps.push(wide);
const r = ps.map((p) => ({ ...p, t: "t" + p.n }));
console.log(r, JSON.stringify(r));
for (const x of r) console.log(Object.keys(x).join(), "o" in x, "z" in x);
const q = ps.map((p) => ({ ...p, n: p.n * 2 }));
console.log(JSON.stringify(q), q[2]);
const first = ps.map((p) => ({ t: 1, ...p }));
console.log(JSON.stringify(first));
const over = ps.map((p) => ({ ...p, o: "set" }));
console.log(JSON.stringify(over));
function two(a: { x: number }, b: { y: string }) {
  return { ...a, ...b };
}
console.log(
  two({ x: 1 }, { y: "y" }),
  JSON.stringify(two({ x: 1 }, { y: "y" })),
);
interface Q {
  id: string;
  o?: string;
  n: number;
}
const qs: Q[] = [
  { id: "a", n: 1 },
  { id: "b", o: "o", n: 2 },
];
const set = qs.map((q) => ({ ...q, o: "set" }));
console.log(
  set,
  JSON.stringify(set),
  set.map((q) => Object.keys(q).join()),
);
export {};
