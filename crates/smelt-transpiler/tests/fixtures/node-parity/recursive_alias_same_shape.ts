// Two recursive aliases of one shape, assigned to each other: one object, two names.
type A = { v: number; next: A | null };
type B = { v: number; next: B | null };
type L = { k: "end" } | { k: "more"; v: number; rest: L };
type M = { k: "end" } | { k: "more"; v: number; rest: M };
type Same = L;

function sumB(b: B | null): number {
  return b === null ? 0 : b.v + sumB(b.next);
}
function depth(m: M): number {
  return m.k === "end" ? 0 : 1 + depth(m.rest);
}
function bump(m: M): void {
  if (m.k === "more") {
    m.v += 10;
    bump(m.rest);
  }
}

const a: A = { v: 1, next: { v: 2, next: { v: 3, next: null } } };
const b: B = a;
b.v = 5;
console.log(sumB(b), a.v, a === b);
if (b.next) b.next.v = 7;
console.log(a.next?.v, a.next === b.next);

const l: L = { k: "more", v: 1, rest: { k: "more", v: 2, rest: { k: "end" } } };
const m: M = l;
const s: Same = l;
bump(m);
console.log(depth(m), JSON.stringify(l), l === m, s === l);
const erased = l as unknown as M;
console.log(JSON.stringify(erased), Object.keys(l).join());
