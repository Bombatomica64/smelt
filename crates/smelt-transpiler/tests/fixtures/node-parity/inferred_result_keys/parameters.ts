// A spread of a value whose type is a parameter.
interface A {
  a: number;
  b: string;
}
function outer<T extends A>(source: T, n: number): string {
  const made = [n].map((t) => ({ ...source, t }));
  return JSON.stringify(made) + Object.keys(made[0]!).join();
}
console.log(outer({ a: 1, b: "b" }, 2));
console.log(outer({ b: "b", a: 1, more: true }, 2));
function both<T extends A>(source: T & { c: number }, n: number): string {
  const made = [n].map((t) => ({ ...source, t }));
  return JSON.stringify(made);
}
console.log(both({ a: 1, b: "b", c: 3 }, 2));
class Holder<T extends A> {
  kept: T;
  constructor(kept: T) {
    this.kept = kept;
  }
  rows(n: number): string {
    return JSON.stringify([n].map((t) => ({ ...this.kept, t })));
  }
}
console.log(new Holder({ a: 1, b: "b" }).rows(4));
export {};
