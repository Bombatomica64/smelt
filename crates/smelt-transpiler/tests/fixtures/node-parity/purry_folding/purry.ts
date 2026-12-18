type StrictFunction = (...args: never) => unknown;

export function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
  const diff = fn.length - args.length;
  if (diff === 0) {
    // @ts-expect-error [ts2345] -- the arguments are the overload's own.
    return fn(...args);
  }
  throw new Error("Wrong number of arguments");
}
