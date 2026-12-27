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
const rest = <T, K>(items: T[], func: (...items: T[]) => K): string => {
  const held = tryit(func);
  const [, r1] = held(...items) as [any, K];
  const [, r2] = held() as [any, K];
  return `${r1} ${r2}`;
};
const headed = <T, K>(first: string, items: T[], func: (first: string, ...items: T[]) => K): string => {
  const held = tryit(func);
  const [, r1] = held(first, ...items) as [any, K];
  const [, r2] = held(first) as [any, K];
  return `${r1} ${r2}`;
};
function counted<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => string {
  return (...args: A) => `${args.length}:${String(f(...args))}`;
}
const count = <T, K>(a: T, func: (a: T, b?: T) => K): string => {
  const held = counted(func);
  return [held(a), held(a, a), held(a, undefined)].join(" ");
};
console.log(one(4, (n: number) => n * 10), one("q", (s: string) => { throw new Error(s + "!"); }));
console.log(one([1, 2], (xs: number[]) => xs.length));
console.log(two(4, "b", (n: number, s: string) => s.repeat(n)));
console.log(optional(3, (a: number, b: number = 100) => a + b));
console.log(rest([1, 2, 3], (...xs: number[]) => xs.length * 10 + (xs[2] ?? 0)));
console.log(headed("h", [1, 2], (h: string, ...xs: number[]) => h + xs.join("-")));
console.log(count(2, (a: number, b?: number) => a + (b ?? 0)));
export {};
