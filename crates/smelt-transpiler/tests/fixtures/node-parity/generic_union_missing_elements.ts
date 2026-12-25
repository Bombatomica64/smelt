// Reading past the end of a list of unions with a type parameter answers undefined.
class Dog { constructor(public age: number) {} }
class Bag<T> {
  many: (T | string)[] = [];
  constructor(first: T) { this.many.push(first); }
  gone(i: number): boolean { return this.many[i] === undefined; }
  kind(i: number): string { return typeof this.many[i]; }
}
function list<T>(o: (Dog | T)[], i: number): Dog | T { return o[i]; }
function there<T>(o: (Dog | T)[], i: number): boolean { return o[i] !== undefined; }
function kind<U>(o: (U[] | string)[], i: number): string { return typeof o[i]; }
const n = new Bag<number>(1);
console.log(n.gone(0), n.gone(9), n.kind(9));
const p: (Dog | string)[] = [new Dog(1), "a"];
console.log(there(p, 9), there(p, 1), kind([[1], "a"], 9), kind([[1], "a"], 0));
const v = list(p, 9); console.log(v, v === undefined);
console.log(list(p, 9));
export {};
