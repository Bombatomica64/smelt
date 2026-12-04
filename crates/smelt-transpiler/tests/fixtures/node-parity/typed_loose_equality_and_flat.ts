// JavaScript `==` across primitive kinds, and `flat()` over a union element,
// on typed operands: every pair of kinds IsLooselyEqual compares, and a flat
// with no depth argument (depth 1).

function looseNumberBigint(a: bigint, b: number | bigint): boolean {
  return a == b;
}

type Primitive = number | string | bigint | boolean;

function looseMixed(a: number | string, b: Primitive): boolean {
  return a == b;
}

function looseNotEqual(a: string | boolean | number, b: number): boolean {
  return a != b;
}

function looseBigintString(a: bigint | string, b: string): boolean {
  return a == b;
}

const numbersOrBigints: (number | bigint)[] = [2, 2n, 2.5, NaN, Infinity, -Infinity, 3n, 0, -0];
console.log("bigint==number|bigint:", numbersOrBigints.map((value) => looseNumberBigint(2n, value)).join(","));
console.log("0n==:", numbersOrBigints.map((value) => looseNumberBigint(0n, value)).join(","));

const lefts: (number | string)[] = [1, "1", " 1 ", "", 0, "0x10", "abc", NaN, 16, "16", "1n"];
const rights: (bigint | boolean)[] = [1n, true, false, 0n, 16n];
for (const right of rights) {
  console.log("mixed", String(right), lefts.map((left) => looseMixed(left, right)).join(","));
}

const texts: (string | boolean)[] = ["1", "", "0", true, false, " 2 ", "x"];
console.log("!=:", texts.map((text) => looseNotEqual(text, 1)).join(","), texts.map((text) => looseNotEqual(text, 0)).join(","));

console.log("bigint==string:", ["10", "0x0a", " 10 ", "10.0", "1e1", "", "abc", "-10"].map((text) => looseBigintString(10n, text)).join(","));
console.log("0n==string:", ["", " ", "0", "-0", "0b0"].map((text) => looseBigintString(0n, text)).join(","));

const nested: (number | number[])[] = [1, [2, 3], 4, [], [5]];
const flattened = nested.flat();
console.log("flat:", flattened.length, flattened.join(","), flattened.reduce((sum, value) => sum + value, 0));
const deeper: (string | (string | string[])[])[] = ["a", ["b", ["c"]], "d"];
console.log("flat deeper:", JSON.stringify(deeper.flat()));

// Two scalars of one kind (the only scalar pairs `tsc` accepts): strict
// equality, no union match; NaN stays unequal to itself.
function scalarNumbers(a: number, b: number): boolean {
  return a == b;
}
function scalarStrings(a: string, b: string): boolean {
  return a != b;
}
function scalarBigints(a: bigint, b: bigint): boolean {
  return a == b;
}
function scalarBools(a: boolean, b: boolean): boolean {
  return a == b;
}
console.log("scalar number==:", [1, 0, -0, NaN].map((value) => scalarNumbers(value, 0) || scalarNumbers(value, value)).join(","));
console.log("scalar string!=:", ["a", "", "1"].map((text) => scalarStrings(text, "a")).join(","));
console.log("scalar bigint==:", [7n, -7n, 0n].map((value) => scalarBigints(value, 7n)).join(","));
console.log("scalar bool==:", [true, false].map((value) => scalarBools(value, true)).join(","));
