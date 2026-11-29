// A JavaScript subscript is a property key. Only a canonical array index
// (an integral number, `-0` included since `ToString(-0)` is "0") names an
// element; `1.5`, `-0.5`, `NaN`, `Infinity` and an integer past the array's
// range name a property the array does not have, so the read is `undefined`.

function readAt(xs: number[], i: number): number | undefined {
  return xs[i];
}

function charAt(s: string, i: number): string | undefined {
  return s[i];
}

function readOptional(xs: number[] | undefined, i: number): number | undefined {
  return xs?.[i];
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readErased(v: any, i: number): unknown {
  return v[i];
}

function describe(value: number | string | undefined): string {
  return value === undefined ? "undefined" : String(value);
}

const xs: number[] = [10, 20, 30];
const s: string = "abc";
const keys: number[] = [1, -1, 1.5, -0.5, NaN, Infinity, -Infinity, -0, 2 ** 60, -(2 ** 60), 2];

for (const k of keys) {
  console.log(`xs[${k}] = ${describe(readAt(xs, k))}`);
  console.log(`s[${k}] = ${describe(charAt(s, k))}`);
  console.log(`xs?.[${k}] = ${describe(readOptional(xs, k))}`);
  console.log(`any[${k}] = ${String(readErased(xs, k))}; anyString[${k}] = ${String(readErased(s, k))}`);
}

for (let i = 0; i < 6; i++) {
  const half = i / 2;
  console.log(`xs[${i}/2] = ${describe(xs[half])}; s[${i}/2] = ${describe(charAt(s, half))}`);
}

let total = 0;
for (const k of keys) {
  const value = xs[k];
  if (value !== undefined) {
    total += value;
  }
}
console.log(`hits sum to ${total}`);
