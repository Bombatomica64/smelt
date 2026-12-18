// A plain function returning a generic function: the returned signature's
// `T` is the function's own, fixed where each value is used.
function take(n: number): <T>(items: T[]) => T[] {
  return <U>(items: U[]) => items.slice(0, n);
}

// The same, with the returned arrow typed by the signature alone.
function drop(n: number): <T>(items: T[]) => T[] {
  return (items) => items.slice(n);
}

// A type parameter only the return names, in a plain value.
function emptyOf<T>(): T[] {
  return [];
}

// A generic function type reached through an alias.
type Wrap = <T>(value: T) => T[];
function wrapper(): Wrap {
  return (value) => [value];
}

// A generic function type through an alias, whose body returns a constant of
// it: the constant is a generic value no Rust type holds, so the function
// stays erased, and a value bound to a name keeps its own rest list.
type Probe = <T>(first: T, ...rest: any) => T;
const probeImplementation: Probe = (first, ...rest: any[]) => {
  console.log(`rest: ${rest.length}`);
  return first;
};
function probe(): Probe {
  return probeImplementation;
}

function apply<A, B>(value: A, fn: (a: A) => B): B {
  return fn(value);
}

const firstTwo = apply([1, 2, 3], take(2));
console.log(firstTwo.map((x) => x + 1));
const words = take(1)(["a", "b"]);
console.log(words.map((w) => w.toUpperCase()));
console.log(take(5)([true, false]));
console.log(take(0)([1]).length);
const rest = apply(["x", "y", "z"], drop(1));
console.log(rest.join("-"));
console.log(drop(9)([1, 2]).length);
const nums: number[] = emptyOf();
nums.push(4);
console.log(nums.map((x) => x * 2));
const labels: string[] = emptyOf();
console.log(labels.length);
const wrapped = wrapper()(7);
console.log(wrapped[0] + 1);
console.log(apply("s", wrapper()).map((s) => s.toUpperCase()));
const id = probe();
console.log(id("hello", 1, 2));
console.log(apply(4, probe()) + 1);
