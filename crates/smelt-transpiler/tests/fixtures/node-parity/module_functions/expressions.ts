// Function expressions that call each other.
const isEven = function (n: number): boolean { return n === 0 ? true : isOdd(n - 1); };
const isOdd = function (n: number): boolean { return n === 0 ? false : isEven(n - 1); };
console.log(isEven(6), isEven(5));
function fromFn(): boolean { return isOdd(3); }
console.log(fromFn());
export {};
