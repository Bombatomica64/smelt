// An overload returning a generic function (`take(n)` returns
// `<T>(array: readonly T[]) => T[]`) has no single Rust type: no closure is
// generic. The checker fixes `T` where the value is used, once per call of
// `take`, so each call's body is the implementation at that instance.

// A data-last helper: the call fixes every argument but the data.
function curryLast(
  fn: (...args: any) => unknown,
  args: readonly unknown[],
): unknown {
  const diff = fn.length - args.length;
  if (diff === 0) {
    return fn(...args);
  }
  if (diff === 1) {
    return (data: unknown) => fn(data, ...args);
  }
  throw new Error("Wrong number of arguments");
}

function takeImplementation<T>(array: readonly T[], n: number): T[] {
  return array.slice(0, n);
}

function take<T>(array: readonly T[], n: number): T[];
function take(n: number): <T>(array: readonly T[]) => T[];
function take(...args: readonly unknown[]): unknown {
  return curryLast(takeImplementation, args);
}

function apply<A, B>(value: A, fn: (a: A) => B): B {
  return fn(value);
}

const xs = [1, 2, 3];
console.log(take(xs, 2));
// Passed to `apply` with a `number[]`: the number instance.
const firstTwo = apply(xs, take(2));
console.log(firstTwo.map((x) => x * 10));
// Called at once on strings: the string instance.
const words = take(1)(["a", "b"]);
console.log(words.map((w) => w.toUpperCase()));
// The same instance again, with nothing to keep.
const none = apply(["x", "y"], take(0));
console.log(none.length);
// More than the list holds.
console.log(apply([true, false], take(5)));

// A guard overload: the predicate is erased (`isString` holds an unbound
// `T`), and the negated guard is stored at the union it is called with.
function isNot<T, S extends T>(
  predicate: (data: T) => data is S,
): (data: T) => data is Exclude<T, S>;
function isNot<T>(predicate: (data: T) => boolean): (data: T) => boolean;
function isNot<T>(predicate: (data: T) => boolean) {
  return (data: T): boolean => !predicate(data);
}
function isString<T>(data: T | string): data is string {
  return typeof data === "string";
}
const mixed: Array<string | number | Date> = ["a", 1, new Date(0)];
console.log(isNot(isString)(mixed[0]), isNot(isString)(mixed[1]));
