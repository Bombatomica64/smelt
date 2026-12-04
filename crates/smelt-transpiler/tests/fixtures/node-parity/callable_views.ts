// Rule B of docs/design/variadic-callable-generics.md: a type parameter
// bounded by a callable that admits every argument list is read as
// `(...args: FArgs) => FRet`. Lifted, it takes and returns the caller's
// function at its own argument tuple; dropped (an erased callback binds no
// tuple), it reads as its bound did.

function negate<F extends (...args: any[]) => boolean>(func: F): F {
  return ((...args: any[]) => !func(...args)) as F;
}

function once<F extends (...args: any[]) => any>(func: F): F {
  let called = false;
  let cache: ReturnType<F>;
  return function (...args: Parameters<F>): ReturnType<F> {
    if (!called) {
      called = true;
      cache = func(...args);
    }
    return cache;
  } as F;
}

// The caller's slot is the erased function; the result crosses into it.
function before<F extends (...args: any[]) => any>(n: number, func: F): (...args: Parameters<F>) => ReturnType<F> | undefined {
  let counter = 0;
  return (...args: Parameters<F>) => {
    if (++counter < n) {
      return func(...args);
    }
    return undefined;
  };
}

// A void bound: the callback's own return is produced and discarded.
function tap<F extends (...args: any[]) => void>(func: F, log: string[]): (...args: Parameters<F>) => void {
  return (...args: Parameters<F>) => {
    log.push("call");
    func(...args);
  };
}

// An overload sharing `F` with the implementation, whose return the caller
// reads off the implementation.
function partial<T1, R>(func: (arg1: T1) => R, arg1: T1): () => R;
function partial<F extends (...args: any[]) => any>(func: F, ...partialArgs: any[]): (...args: any[]) => ReturnType<F>;
function partial<F extends (...args: any[]) => any>(func: F, ...partialArgs: any[]): (...args: any[]) => ReturnType<F> {
  return function (...providedArgs: any[]) {
    return func(...partialArgs, ...providedArgs);
  };
}

const isEven = (n: number) => n % 2 === 0;
const odd = negate(isEven);
console.log(odd(3), odd(4));

const add = (a: number, b: number) => a + b;
const addOnce = once(add);
console.log(addOnce(1, 2), addOnce(10, 20));

const greet = (name: string, punct: string) => `hi ${name}${punct}`;
const limited = before(3, greet);
console.log(limited("a", "!"), limited("b", "?"), limited("c", "."));

const log: string[] = [];
const tapped = tap((x: number) => x * 2, log);
tapped(5);
tapped(6);
console.log(log.join(","));

const sum3 = function (a: any, b: any, c: any) {
  return a + b + c;
};
const plusOne = partial(sum3, 1);
console.log(plusOne(2, 3));
const makeAdder = function (a: any, b: any) {
  return (c: any) => a + b + c;
};
console.log(partial(makeAdder, 1)(2)(3));
// The partial result read through another overloaded generic: its return
// (`ReturnType<F>`, the erased value) instantiates `curry`'s `R`.
interface Curried1<T1, R> {
  (): Curried1<T1, R>;
  (t1: T1): R;
}
function curry<T1, R>(func: (t1: T1) => R): Curried1<T1, R>;
function curry(func: (...args: any[]) => any): (...args: any[]) => any;
function curry(func: (...args: any[]) => any): (...args: any[]) => any {
  return (...args: any[]) => func(...args);
}
const curried = curry(partial(makeAdder, 1));
console.log(curried(2)(3));

// An erased callback: the view of `once` is still kept for the typed calls
// above, and this call reaches it through the erased instantiation.
const erased: any = (x: number) => x * 10;
const erasedOnce = once(erased);
console.log(erasedOnce(4), erasedOnce(5));
const erased2: any = (a: number, b: number) => a + b;
const erasedOnce2 = once(erased2);
console.log(erasedOnce2(1, 2));
function onceOfAny(f: any) {
  return once(f);
}
console.log(onceOfAny((a: number, b: number) => a * b)(6, 7));
