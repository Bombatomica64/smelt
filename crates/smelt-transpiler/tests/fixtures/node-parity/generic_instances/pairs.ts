// A union of pairs, returned by a function without type parameters.
type Outcome = [Error, undefined] | [undefined, number];
function halve(n: number): Outcome {
  if (n % 2 !== 0) return [new Error("odd"), undefined];
  return [undefined, n / 2];
}
type Loose = [unknown, undefined] | [undefined, number];
function loose(n: number): Loose {
  try { if (n < 0) throw { exited: n }; return [undefined, n]; } catch (e) { return [e, undefined]; }
}
const [bad, half] = halve(8);
console.log(bad, half);
console.log(halve(3)[0]?.message);
const [thrown, value] = loose(-2);
console.log(thrown, value, loose(4)[1]);
