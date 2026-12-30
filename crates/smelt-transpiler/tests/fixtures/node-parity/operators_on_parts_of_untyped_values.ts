// The parts of an untyped entry, taken apart, in every kind of operator.
const m: any = new Map<string, number>([["a", 1], ["b", 2]]);
for (const [k, v] of m) {
  console.log(k + k, v + v, k + v, v + 1, 1 + v, k + "!", "!" + k);
  console.log(v * v, v - 1, -v, +v, v % 2, v ** 3, v < 2, k < "b", v & 1, ~v, !v);
  console.log(k === "a", v == 1, `${k}${v}`, typeof k, k ? "yes" : "no", v ?? 0);
  let t = k; t += v; let n = v; n += v; n++; console.log(t, n);
}
const [x, y]: any = [1]; console.log(x + y, x + x, y + "s", y + y);
const pairs: any = [["p", 3], ["q"]];
for (const [a, b] of pairs) console.log(a + b, b + 1, b + b);
const big: any = [[1n, 2n]]; for (const [a, b] of big) console.log(a + b);
const words: any = [["a", "b"], ["b", "a"], ["10", "9"], [10, 9], ["10", 9], [undefined, 1]];
for (const [a, b] of words) console.log(a < b, a <= b, a > b, a >= b);
const pw: any = 2; const text: any = "3"; console.log(pw ** 3, pw ** text, text ** pw, 2 ** pw); let grown = pw; grown **= 2; console.log(grown);
// Read before its assignment, a number is `undefined`, whose power is `NaN`.
function early(): number { return late ** 2; }
console.log(early());
var late: number = 5;
console.log(early());
