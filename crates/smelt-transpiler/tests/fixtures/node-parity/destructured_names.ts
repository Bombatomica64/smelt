// Destructuring into names that already exist: objects, defaults, rests, loop targets.
export {};
function f(): void {
  let a = 0;
  let b = "";
  let rest: { c: number } = { c: 0 };
  const o = { a: 1, b: "x", c: 3 };
  ({ a, b } = o);
  console.log(a, b);
  ({ a: b2.v, ...rest } = { a: 5, c: 9 });
  console.log(b2.v, rest.c);
  ({ a = 7 } = {} as { a?: number });
  console.log(a);
}
const b2 = { v: 0 };
f();
let p = 0;
let q = 0;
({ p, q } = { p: 2, q: 3 });
console.log(p, q);
for ({ p, q } of [
  { p: 4, q: 5 },
  { p: 6, q: 7 },
])
  console.log(p + q);
