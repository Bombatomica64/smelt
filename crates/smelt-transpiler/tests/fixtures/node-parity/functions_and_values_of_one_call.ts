// What a call's type parameters are, where a function and an object of functions name them.
class C1 { base = 2; }
function twice1<T, A extends unknown[], R>(value: (this: T, ...args: A) => R, more: { name: string }): (this: T, ...args: A) => R {
  return function (this: T, ...args: A): R { console.log(more.name); return value.call(this, ...args); };
}
const g1: (this: C1, x: number) => number = twice1(function (this: C1, x: number): number { return x + this.base; }, { name: "a" });
console.log(g1.call(new C1(), 2));
class C2 { base = 2; }
function twice2<T, A extends unknown[], R>(value: (this: T, ...args: A) => R, more: { get(o: T): (this: T, ...args: A) => R }): (this: T, ...args: A) => R {
  return function (this: T, ...args: A): R { return value.call(this, ...args); };
}
function run2(this: C2, x: number): number { return x + this.base; }
const g2: (this: C2, x: number) => number = twice2(function (this: C2, x: number): number { return x + this.base; }, { get: (o: C2) => run2 });
console.log(g2.call(new C2(), 2));
class C3 { base = 2; }
function twice3<T, A extends unknown[], R>(value: (...args: A) => R, more: { get(o: T): (...args: A) => R }): (...args: A) => R {
  return function (...args: A): R { return value(...args); };
}
function run3(x: number): number { return x + 1; }
const g3: (x: number) => number = twice3(function (x: number): number { return x + 2; }, { get: (o: C3) => run3 });
console.log(g3(2));
class C4 { base = 2; }
function twice4<T, A extends unknown[], R>(value: (o: T, ...args: A) => R, more: { get(o: T): (o: T, ...args: A) => R }): (o: T, ...args: A) => R {
  return function (o: T, ...args: A): R { return value(o, ...args); };
}
const g4: (o: C4, x: number) => number = twice4(function (o: C4, x: number): number { return x + o.base; }, { get: (o: C4) => (o: C4, x: number) => x });
console.log(g4(new C4(), 2));
export {};
