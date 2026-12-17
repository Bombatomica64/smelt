// A self-written dual (data-first / data-last) dispatcher: the arity of the
// implementation against the number of arguments the call passed decides
// whether the call runs now or returns a function of the data.
export type StrictFunction = (...args: never) => unknown;

export function purry(fn: StrictFunction, args: readonly unknown[]): unknown {
  const missing = fn.length - args.length;
  if (missing === 0) {
    // @ts-expect-error [ts2345] -- the overloads checked the arguments
    return fn(...args);
  }
  if (missing === 1) {
    return dataLast(fn, args);
  }
  throw new Error("Wrong number of arguments");
}

function dataLast(fn: StrictFunction, args: readonly unknown[]): unknown {
  // @ts-expect-error [ts2345] -- the overloads checked the arguments
  return (data: unknown): unknown => fn(data, ...args);
}
