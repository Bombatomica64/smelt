// `map` is said to answer `boolean[]` here, which only its last overload says.
interface Curried<A, R> {
  (): Curried<A, R>;
  (first: A): R;
}
const hole = Symbol("hole");
function curry<A, R>(run: (first: A) => R, arity?: number): Curried<A, R>;
function curry(run: (...args: any[]) => any, arity?: number): (...args: any[]) => any;
function curry(run: (...args: any[]) => any, arity: number = run.length): ((...args: any[]) => any) & { hole: symbol } {
  const wrapper = function (...early: any[]) {
    if (early.filter((item) => item !== hole).length >= arity) return run(...early);
    return (...late: any[]) => run(...early.map((item) => (item === hole ? late.shift() : item)), ...late);
  };
  wrapper.hole = hole;
  return wrapper;
}
function ary<F extends (...args: any[]) => any>(run: F, count: number): (...args: any[]) => ReturnType<F> {
  return (...args: any[]) => run(...args.slice(0, count));
}
function map<T, R>(items: T[], by: (item: T) => R): R[];
function map(items: object, by?: object): boolean[];
function map(items: any, by?: any): any[] {
  return items.map((item: any) => by(item));
}
function flow<A extends any[], R1, R2>(f1: (...args: A) => R1, f2: (a: R1) => R2): (...args: A) => R2;
function flow(...funcs: Array<(...args: any[]) => any>): (...args: any[]) => any;
function flow(...funcs: Array<(...args: any[]) => any>): (...args: any[]) => any {
  return function (this: any, ...args: any[]) {
    let result = funcs.length ? funcs[0].apply(this, args) : args[0];
    for (let i = 1; i < funcs.length; i++) result = funcs[i].call(this, result);
    return result;
  };
}
function uniq<T>(items: readonly T[]): T[] {
  return [...new Set(items)];
}
const curried = curry(ary(map, 2), 2);
// @ts-expect-error `hole` is not on the type `curry` answers.
const getProp = curried(curried.hole, (value: { a: any }) => value.a);
const objects = [{ a: 1 }, { a: 2 }, { a: 1 }];
const combined = flow(getProp, uniq);
console.log(combined(objects));
