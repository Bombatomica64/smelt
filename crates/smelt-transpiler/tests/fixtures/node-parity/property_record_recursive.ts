// A recursive record seen as another of its shape: kept, written on both sides, compared.
type A = { v: number; next: A | null };
type B = { v: number; next: B | null };
const kept: B[] = [];
function keep(b: B): void { kept.push(b); }
const a: A = { v: 1, next: { v: 2, next: null } };
keep(a);
a.next!.v = 20;
console.log(kept[0]!.next!.v, kept[0]!.next === a.next, kept[0] === a);
a.next = { v: 30, next: null };
console.log(kept[0]!.next!.v);
kept[0]!.next = { v: 40, next: null };
console.log(a.next.v, JSON.stringify(a));
const built: B = { v: 50, next: { v: 51, next: null } };
kept[0]!.next = built;
built.next!.v = 52;
console.log(a.next.next?.v, a.next === built, JSON.stringify(a));
kept[0]!.next = null;
console.log(a.next, a);
export {};
