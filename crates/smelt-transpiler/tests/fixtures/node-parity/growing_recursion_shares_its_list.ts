// A recursion at a larger type hands its callback the list itself, as the one the caller holds.
function each<T>(xs: T[], f: (x: T, i: number, all: T[]) => void): void {
  for (let i = 0; i < xs.length; i++) f(xs[i], i, xs);
}
function twice<T>(xs: T[], f: (x: T, i: number, all: T[]) => void, n: number): void {
  if (n > 0) { twice([xs], (x: T[], i: number, all: T[][]) => { all[0].push(xs[0]); f(x[0], i, all[0]); }, n - 1); return; }
  each(xs, f);
}
const ns = [1, 2];
twice(ns, (x, i, all) => { if (i === 0) all.push(x + 5); }, 0);
twice(ns, (x, i, all) => { if (i === 0) all.push(x + 5); }, 1);
console.log(ns);
