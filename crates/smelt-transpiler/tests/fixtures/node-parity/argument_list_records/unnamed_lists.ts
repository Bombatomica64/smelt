const tryit = <Args extends any[], Return>(func: (...args: Args) => Return) => {
  return (...args: Args): Return extends Promise<any>
    ? Promise<[Error, undefined] | [undefined, Awaited<Return>]>
    : [Error, undefined] | [undefined, Return] => {
    try {
      const result = func(...args);
      return [undefined, result] as Return extends Promise<any>
        ? Promise<[Error, undefined] | [undefined, Awaited<Return>]>
        : [Error, undefined] | [undefined, Return];
    } catch (err) {
      return [err as any, undefined] as Return extends Promise<any>
        ? Promise<[Error, undefined] | [undefined, Awaited<Return>]>
        : [Error, undefined] | [undefined, Return];
    }
  };
};
const one = <T, K>(item: T, func: (item: T) => K): string => {
  const [error, result] = tryit(func)(item) as [any, K];
  return error ? `error ${error.message}` : `ok ${result}`;
};
const two = <T, U, K>(a: T, b: U, func: (a: T, b: U) => K): string => {
  const [error, result] = tryit(func)(a, b) as [any, K];
  return error ? `error ${error.message}` : `ok ${result}`;
};
const optional = <T, K>(a: T, func: (a: T, b?: T) => K): string => {
  const held = tryit(func);
  const [, r1] = held(a) as [any, K];
  const [, r2] = held(a, a) as [any, K];
  const [, r3] = held(a, undefined) as [any, K];
  return `${r1} ${r2} ${r3}`;
};
// This call names its list, so `tryit` keeps it as a type parameter; the calls
// from the generic functions above cannot.
const [, named] = tryit((x: number) => x + 1)(41) as [any, number];
console.log(named);
console.log(one(4, (n: number) => n * 10), one("q", (s: string) => { throw new Error(s + "!"); }));
console.log(two(4, "b", (n: number, s: string) => s.repeat(n)));
console.log(optional(3, (a: number, b: number = 100) => a + b));
export {};
