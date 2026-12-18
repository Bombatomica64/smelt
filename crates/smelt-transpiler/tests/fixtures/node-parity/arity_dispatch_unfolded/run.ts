type AnyFn = (...args: never) => unknown;
export function dispatch(impl: AnyFn, given: readonly unknown[]): unknown {
  if (given.length === impl.length) {
    // @ts-expect-error -- the arguments are the overload's own.
    return impl(...given);
  }
  throw new Error("bad arity " + given.length + " vs " + impl.length);
}
