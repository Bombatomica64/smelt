// A destructuring assignment is an expression whose value is its right side.
export {};
let a = 0;
let b = 0;
const r = ([a, b] = [1, 2]);
console.log(r.length, a, b);
const o = { a: 5, b: 6, c: 7 };
let c: number;
const same = ({ a, c } = o);
console.log(same === o, a, c);
const swap = (): number[] => ([a, b] = [b, a]);
console.log(swap().join(), a, b);
function next(xs: string[]): string {
  let head: string | undefined;
  let out = "";
  while ((([head] = xs), head !== undefined)) {
    out += head;
    xs.shift();
  }
  return out;
}
console.log(next(["x", "y"]));
let m: number;
let n: number;
m = n = 3;
[m, [n]] = [8, [9]];
console.log(m, n);
const bump = (): void => {
  [a, b] = [a + 1, b + 1];
};
bump();
bump();
console.log(a, b);
for (let i = 0, j = 5; i < j; [i, j] = [i + 1, j - 1]) console.log(i, j);
