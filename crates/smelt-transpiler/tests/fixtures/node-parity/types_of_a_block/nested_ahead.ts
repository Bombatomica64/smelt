export {};
function nested(): string {
  function inner(): string {
    const f = (x: P): string => x.a + x.q.b;
    interface P { a: string; q: Q }
    interface Q { b: string }
    return f({ a: "1", q: { b: "2" } });
  }
  return inner();
}
const o = { m(): string { const f = (x: P): string => x.c; interface P { c: string } return f({ c: "c" }); } };
interface P { z: number }
const p: P = { z: 1 };
console.log(nested(), o.m(), p.z);
