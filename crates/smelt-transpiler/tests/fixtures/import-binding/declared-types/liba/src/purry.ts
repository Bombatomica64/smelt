type StrictFunction = (...args: any) => unknown;
export function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
  const diff = fn.length - args.length;
  if (diff === 0) return fn(...args);
  if (diff === 1) return (data: unknown) => fn(data, ...args);
  throw new Error("Wrong number of arguments");
}
