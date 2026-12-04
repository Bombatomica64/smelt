// List functions whose argument list does not lift (Rule A of
// `docs/design/variadic-callable-generics.md`), in the shapes radash writes:
// they read the list as the erased rest list, as before the rule.

type Cache<T> = Record<string, { value: T }>;

// The wrapper takes `...args: any`, so the list reaches an erased value and
// `memoize` is not lifted. `args` is spread back into the typed callbacks.
export const memoize = <TArgs extends any[], TResult>(
  cache: Cache<TResult>,
  func: (...args: TArgs) => TResult,
  keyFunc: ((...args: TArgs) => string) | null,
) => {
  return function callWithMemo(...args: any): TResult {
    const key = keyFunc ? keyFunc(...args) : JSON.stringify({ args });
    const existing = cache[key];
    if (existing !== undefined) return existing.value;
    const result = func(...args);
    cache[key] = { value: result };
    return result;
  };
};

// The key callback is read from an options record typed by the list.
export const memo = <TArgs extends any[], TResult>(
  func: (...args: TArgs) => TResult,
  options: { key?: (...args: TArgs) => string } = {},
) => {
  return memoize({}, func, options.key ?? null) as (...args: TArgs) => TResult;
};

// A list function whose result is a conditional type.
export const tryit = <Args extends any[], Return>(func: (...args: Args) => Return) => {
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

// A generic function hands its own `T`-typed callback to the list function.
export const settle = <T, K>(items: T[], func: (item: T) => K): string[] => {
  const out: string[] = [];
  for (const item of items) {
    const [error, result] = tryit(func)(item) as [any, K];
    out.push(error ? `error ${error.message}` : `ok ${result}`);
  }
  return out;
};
