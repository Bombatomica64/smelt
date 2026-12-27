type F = (...a: any[]) => any;
function curry(fn: F): F {
  return function c(...a: any[]): any {
    return a.length >= fn.length ? fn(...a) : (...b: any[]) => c(...a, ...b);
  };
}
const three = (a: number, b: number, c: number) => a * 100 + b * 10 + c;
const k = curry(three);
console.log(k(1)(2)(3), k(1, 2)(3), k(1, 2, 3), k()(1)(2, 3), k(1, 2, 3, 4), k.length);
export {};
