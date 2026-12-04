// Rule A of docs/design/variadic-callable-generics.md: a type parameter bounded
// by an erased array that types a callback rest (`A extends unknown[]` in
// `(...args: A) => R`) stands for the whole argument list, a Rust tuple.
// Rule A: a type parameter bounded by an erased array that types a callback's rest.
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

function negate<A extends unknown[]>(predicate: (...args: A) => boolean): (...args: A) => boolean {
  return (...args: A) => !predicate(...args);
}

function after<A extends unknown[], R>(n: number, f: (...args: A) => R): (...args: A) => R | undefined {
  let count = 0;
  return (...args: A) => {
    count += 1;
    if (count >= n) {
      return f(...args);
    }
    return undefined;
  };
}

function callWith<A extends unknown[], R>(f: (...args: A) => R, ...args: A): R {
  return f(...args);
}

function apply<A extends unknown[], R>(f: (...args: A) => R, args: A): R {
  return f.apply(null, args);
}

// A spread of a plain array into a callback whose rest is an argument list.
function spreadAll<A extends unknown[], R>(f: (...args: A) => R): (...xs: A) => R {
  return (...xs: A) => f(...xs);
}

const add = (a: number, b: number): number => a + b;
const greet = (name: string, times: number): string => name.repeat(times);
const isEven = (n: number): boolean => n % 2 === 0;

const addOnce = once(add);
console.log(addOnce(1, 2), addOnce(10, 20));
const greetOnce = once(greet);
console.log(greetOnce("ab", 3));
const odd = negate(isEven);
console.log(odd(3), odd(4));
const both = negate((a: number, b: string) => b.length === a);
console.log(both(2, "ab"), both(1, "ab"));
const third = after(3, add);
console.log(third(1, 1), third(2, 2), third(3, 3));
console.log(callWith(add, 4, 5));
console.log(spreadAll(greet)("x", 4));
console.log(spreadAll(isEven)(8));
const noArgs = once((): number => 42);
console.log(noArgs(), noArgs());
console.log(apply(add, [1, 2]));
