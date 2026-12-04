// The seams of an argument-list type parameter (Rule A of
// docs/design/variadic-callable-generics.md): erased and typed callables
// crossing a tuple-typed rest slot in both directions, a list spread into
// the slot, a callback whose own rest is the list, and lists no callback fixes.
function once<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  let done = false;
  let result: R | undefined;
  return (...args: A): R => {
    if (!done) {
      done = true;
      result = f(...args);
    }
    return result as R;
  };
}

// The returned function is called through an erased reference with more and
// fewer arguments than its list: missing ones read `undefined`, extra ones are dropped.
function describeArgs(a: number, b?: number): string {
  return `${a}/${b === undefined ? "none" : b}`;
}
const typed = once(describeArgs);
const erased: any = typed;
console.log(erased(1, 2, 3));
const erased2: any = once(describeArgs);
console.log(erased2(7));

// An erased function behind a typed argument list: every element of the
// tuple reaches it as its own argument.
const product: any = (a: number, b: number, c: number) => a * b * c;
const typedProduct = once<[number, number, number], number>(product);
console.log(typedProduct(2, 3, 4));

// A list spread into a slot that is an argument list: the whole list is the argument tuple.
function forward<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return ((...xs: any[]) => f(...(xs as A))) as (...args: A) => R;
}
const join3 = (a: string, b: string, c: string): string => a + b + c;
console.log(forward(join3)("x", "y", "z"));

// A callback handed on with `apply`.
function applyAll<A extends unknown[], R>(f: (...args: A) => R): (...args: A) => R {
  return function (this: unknown, ...args: A): R {
    return f.apply(this, args);
  };
}
console.log(applyAll((a: number, b: number) => a - b)(10, 4));

// A list no callback fixes: an erased callback leaves it unbound.
const anySum: any = (...xs: number[]) => xs.reduce((a, b) => a + b, 0);
const onceSum = once(anySum);
console.log(onceSum(1, 2, 3));

function flow<A extends any[], R1, R2>(f1: (...args: A) => R1, f2: (a: R1) => R2): (...args: A) => R2;
function flow(...funcs: Array<(...args: any[]) => any>): (...args: any[]) => any;
function flow(...funcs: Array<(...args: any[]) => any>): (...args: any[]) => any {
  return function (this: any, ...args: any[]) {
    let result = funcs.length ? funcs[0].apply(this, args) : args[0];
    for (let i = 1; i < funcs.length; i++) {
      result = funcs[i].call(this, result);
    }
    return result;
  };
}
function uniq<T>(xs: readonly T[]): T[] {
  return Array.from(new Set(xs));
}
const getProp: any = ((values: Array<{ a: number }>) => values.map((v) => v.a)) as any;
// An overloaded call whose first callback is erased leaves the list unbound.
const objects = [{ a: 1 }, { a: 2 }, { a: 1 }];
const combined = flow(getProp, uniq);
console.log(JSON.stringify(combined(objects)));
const addXY = (x: number, y: number) => x + y;
const sq = (n: number) => n * n;
console.log(flow(addXY, sq)(2, 3));

// A callback in an object typed by the list (`key: arg => ..`): its parameter
// takes the checker's type, not the whole list.
function memo<TArgs extends any[], TResult>(
  func: (...args: TArgs) => TResult,
  options: { key?: (...args: TArgs) => string } = {},
) {
  const cache: Record<string, TResult> = {};
  return ((...args: TArgs) => {
    const k = options.key ? options.key(...args) : JSON.stringify(args);
    if (!(k in cache)) cache[k] = func(...args);
    return cache[k];
  }) as (...args: TArgs) => TResult;
}
let memoCalls = 0;
const byId = memo(
  (arg: { user: { id: string } }) => {
    memoCalls += 1;
    return arg.user.id.toUpperCase();
  },
  { key: (arg) => arg.user.id },
);
console.log(byId({ user: { id: "a" } }), byId({ user: { id: "a" } }), memoCalls);

// A list function whose result is erased (a conditional return), called inside `try`.
const tryit = <Args extends any[], Return>(func: (...args: Args) => Return) => {
  return (
    ...args: Args
  ): Return extends Promise<any>
    ? Promise<[Error, undefined] | [undefined, Awaited<Return>]>
    : [Error, undefined] | [undefined, Return] => {
    try {
      const result = func(...args);
      return [undefined, result] as any;
    } catch (err) {
      return [err as any, undefined] as any;
    }
  };
};
function attempt<T>(func: (exit: (err: any) => void) => T): string {
  try {
    const [err, result] = tryit(func)((err: any) => {
      throw { exited: err };
    }) as [any, T];
    return err ? `failed ${JSON.stringify(err)}` : `ok ${result}`;
  } catch (thrown) {
    return `threw ${JSON.stringify(thrown)}`;
  }
}
console.log(attempt((exit) => 7));
console.log(attempt((exit) => { exit("stop"); return 0; }));
