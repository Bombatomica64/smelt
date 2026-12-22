// A list spread into fixed parameters binds them by position, whatever their
// types, on every fixed-arity call path.
type AnyFn = (...args: any[]) => any;
const three: AnyFn = (a, b, c) => a + b * c;
const nums = [1, 2, 3];
console.log(three(...nums), nums.length);
console.log(three(1, ...nums));
const short = [4];
console.log(three(...short));
const long = [1, 2, 3, 4, 5];
console.log(three(...long));
let built: number[] = [];
for (let i = 1; i <= 3; i++) built.push(i);
console.log(three(...built));

function declared(a: any, b: any, c: any): any {
  return a + b * c;
}
console.log(declared(...(built as [any, any, any])));

class Box {
  scale(a: any, b: any, c: any): any {
    return a + b * c;
  }
}
console.log(new Box().scale(...(built as [any, any, any])));

const local = (a: any, b: any, c: any) => a + b * c;
console.log(local(...(built as [any, any, any])));

// Near misses: typed parameters, a tuple spread, and a rest parameter.
type NumFn = (...args: number[]) => number;
const typed: NumFn = (a, b, c) => a + b * c;
console.log(typed(...built));
const tuple: [number, number, number] = [2, 3, 4];
console.log(three(...tuple));
const sum: AnyFn = (...xs) => xs.length;
console.log(sum(...built), sum(0, ...built));
const words = ["a", "b"];
const join: AnyFn = (x, y) => `${x}-${y}`;
console.log(join(...words));

// Arguments after a list spread land where the list's run-time length puts
// them.
console.log(three(...nums, 4), three(...[1], 4, 5), three(...short, 4, 5));
console.log(typed(...short, 4, 5), typed(...nums, 4), typed(2, ...short, 6));
const parts: string[] = ["a"];
const triple: AnyFn = (x, y, z) => `${x}|${y}|${z}`;
console.log(triple(...parts, "b", "c"), triple(...parts, 7));

// A rest list forwarded with a trailing argument: the trailing value is read
// only when the list is shorter than the parameters before it.
function forward(func: (a: unknown, b: unknown, n: number) => unknown): (...args: unknown[]) => unknown {
  const n = 2;
  return (...args) => func(...args, n);
}
const shown = forward((a, b, n) => `${String(a)}|${String(b)}|${String(n)}`);
console.log(shown("x"), shown("x", "y"), shown("x", "y", "z"));
