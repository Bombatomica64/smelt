// A subscript on an erased (`any`) receiver is a JavaScript property access,
// as on a typed one: only a canonical array index (an integral number, `-0`
// included since `ToString(-0)` is "0") names an element of an array or a
// character of a string. `1.5`, `-0.5`, `NaN`, `Infinity`, a negative index
// and an integer past the range name a property the value does not have, so
// the read is `undefined` (an erased negative key used to count back from the
// end). The typed reads of the same keys are
// examples/typescript/end-to-end/206_fractional_index_is_a_property_key.

// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readErased(v: any, i: number): unknown {
  return v[i];
}

const xs: number[] = [10, 20, 30];
const s: string = "abc";
const keys: number[] = [1, -1, 1.5, -0.5, NaN, Infinity, -Infinity, -0, 2 ** 60, -(2 ** 60), 2];

for (const k of keys) {
  console.log(`any[${k}] = ${String(readErased(xs, k))}; anyString[${k}] = ${String(readErased(s, k))}`);
}

for (let i = 0; i < 6; i++) {
  const half = i / 2;
  console.log(`any[${i}/2] = ${String(readErased(xs, half))}; anyString[${i}/2] = ${String(readErased(s, half))}`);
}
