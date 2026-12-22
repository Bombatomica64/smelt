// Erased code writes `undefined` into a typed list, or leaves slots empty.
// A `number[]` and a list whose element may be `undefined` hold it. Any other
// element type excludes it, and the typed code that uses such an element throws.
function put(xs: unknown[], index: number, value: unknown): number {
  xs[index] = value;
  return xs.length;
}
function text(xs: string[], index: number, value: unknown): string {
  const length = put(xs, index, value);
  try {
    return `${length} read ${xs[1].length}`;
  } catch (error) {
    return `${length} caught ${error instanceof TypeError}`;
  }
}
function rows(xs: number[][], value: unknown): string {
  const length = put(xs, 1, value);
  try {
    return `${length} read ${xs[1].length}`;
  } catch (error) {
    return `${length} caught ${error instanceof TypeError}`;
  }
}

console.log(text(["a", "b"], 1, undefined), text(["a", "b"], 1, "ccc"));
console.log(text(["a"], 3, "d"));
console.log(rows([[1], [2]], undefined), rows([[1], [2]], [7, 8]));

const numbers: number[] = [1, 2];
console.log(put(numbers, 1, undefined), numbers[1] === undefined, numbers.length);
console.log(put(numbers, 4, 5), numbers[3] === undefined, numbers[4], numbers.length);
const maybe: (string | undefined)[] = ["a", "b"];
console.log(put(maybe, 1, undefined), maybe[1] === undefined, maybe.length);
