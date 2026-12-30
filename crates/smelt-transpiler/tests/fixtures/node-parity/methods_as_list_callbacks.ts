// A method or an arrow field handed straight to a list operation, which calls it.
class Counter {
  constructor(public base: number) {}
  arrow = (n: number): string => `${this.base * n}`;
  even(n: number): boolean { return n % 2 === 0; }
  add(sum: number, n: number): number { return sum + n; }
  down(a: number, b: number): number { return b - a; }
  check(n: number): number { if (n > 2) throw new Error(`over ${n}`); return n; }
}
const one = new Counter(10);
console.log([1, 2].map(one.arrow).join(), [1, 2, 4].filter(one.even), [1, 2, 3].reduce(one.add, 0));
console.log([1, 3, 2].sort(one.down), [1, 2].some(one.even), [1, 2].find(one.even));
try { [1, 2, 3].forEach(one.check); } catch (error) { console.log((error as Error).message); }
