// Integers proven through `%`, `*`, `>>`, `Math.floor(a / b)` and the bit
// operators, at the values where JavaScript's numbers and Rust's integers part.
const words = [0, 1, -1, 7, -7, 2147483647, -2147483648, 4294967295, 4294967296, 9007199254740991, -0, 0.5, -3.7, NaN, Infinity];

// -0: an integer has none.
function negativeZero(): string {
  const shown: string[] = [];
  for (let i = -4; i <= 4; i++) {
    const remainder = i % 2;
    const product = i * 0;
    const zeroFirst = 0 * i;
    const floored = Math.floor(i / 4);
    shown.push(`${Object.is(remainder, -0)}${Object.is(product, -0)}${Object.is(zeroFirst, -0)}${Object.is(floored, -0)}${1 / remainder}`);
  }
  return shown.join(" ");
}

// 32 bits: shifts and bit operators wrap there.
function wrapping(): string {
  const shown: number[] = [];
  let word = 1;
  for (let i = 0; i < 40; i++) {
    word = (word * 31 + i) | 0;
    shown.push(word, word >> 3, word >>> 28, word & 255, word ^ i, (word << 5) - word);
  }
  let shifted = 1;
  for (let i = 0; i < 70; i += 7) {
    shifted = 1 << i;
    shown.push(shifted, -1 >>> i, -256 >> i, Math.imul(i, 715827883));
  }
  return shown.join(",");
}

// Lengths and counters near 2^31 and 2^32.
function wide(): string {
  const shown: number[] = [];
  for (let i = 2147483640; i < 2147483660; i += 3) {
    shown.push(i >> 1, i >>> 1, i | 0, i & 1023, (i + i) >> 1, Math.floor((i + i) / 2), i % 1000);
  }
  for (let i = 4294967290; i < 4294967300; i++) {
    shown.push(i >> 1, i >>> 1, i & -4, i % 7, Math.floor(i / 3), Math.trunc(i / 3), (i / 3) | 0);
  }
  return shown.join(",");
}

// Repeated multiplication passes 2^53, where doubles round.
function overflowing(): string {
  let factorial = 1;
  let power = 1;
  for (let i = 1; i < 30; i++) {
    factorial = factorial * i;
    power = power * 3;
    if (power > 9007199254740992) power = power % 1000003;
  }
  let edge = 9007199254740990;
  for (let i = 0; i < 5; i++) edge = edge + 1;
  return `${factorial} ${power} ${edge} ${Math.floor(9007199254740991 / 2)}`;
}

// Private functions: every call is known, so a parameter may be an integer.
function cell(width: number, y: number, x: number): number {
  return ((y + 5) % 5) * width + ((x + width) % width);
}
function neighbours(grid: number[], width: number): number {
  let total = 0;
  for (let y = 0; y < 5; y++) {
    for (let x = 0; x < 6; x++) {
      for (let d = -1; d <= 1; d++) total += grid[cell(width, y + d, x - d)];
    }
  }
  return total;
}
// One call passes a fraction, one a value that arrived erased.
function half(value: number): number {
  return Math.floor(value / 2) + (value % 3);
}
function slot(hash: number, size: number): number {
  return (hash & 0x7fffffff) % size;
}
// The recursion gives its own parameter back.
function gcd(a: number, b: number): number {
  return b === 0 ? a : gcd(b, a % b);
}
function digits(n: number): number {
  return n < 10 ? 1 : 1 + digits(Math.floor(n / 10));
}
// Used as a value too, so it may be called with anything.
function thirds(n: number): number {
  return n % 3;
}
// Exported: its parameters stay numbers.
export function wrapIndex(index: number, size: number): number {
  return ((index % size) + size) % size;
}

function search(sorted: number[], wanted: number): number {
  let low = 0;
  let high = sorted.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (sorted[middle] < wanted) low = middle + 1;
    else high = middle;
  }
  return low;
}

// An integer prints, compares, serializes and keys a map as the number it is.
function asNumbers(): string {
  const byKey = new Map<number, string>();
  const record: Record<number, number> = {};
  const seen = new Set<number>();
  const out: unknown[] = [];
  for (let i = 0; i < 12; i++) {
    const bucket = (i * 7) % 5;
    byKey.set(bucket, `b${bucket}`);
    record[bucket] = i;
    seen.add(bucket);
    out.push(bucket);
  }
  return `${[...byKey.keys()].join()} ${JSON.stringify(record)} ${JSON.stringify([...seen])} ${JSON.stringify(out)} ${byKey.get(3.0)} ${byKey.has(2.5)}`;
}

const holes: number[] = [];
holes[3] = 4;
const parsed = JSON.parse('{"n": 7.5, "m": -0, "k": 12}') as { n: number; m: number; k: number };
const loose: any = 9.5;

console.log(negativeZero());
console.log(wrapping());
console.log(wide());
console.log(overflowing());
console.log(neighbours(Array.from({ length: 30 }, (_, i) => i * i), 6));
console.log(half(9), half(2.5), half(parsed.n), half(parsed.m), half(loose as number));
console.log(slot(parsed.k, 5), words.map((word) => slot(word, 7)).join());
console.log(gcd(1071, 462), gcd(17, 0), digits(1234567), digits(9007199254740991));
console.log(thirds(10), [4, 5.5, -3].map(thirds).map((n) => Object.is(n, -0)).join());
console.log(wrapIndex(-1, 5), wrapIndex(-2.5, 4), wrapIndex(7, 0));
console.log(search([1, 3, 5, 7, 9, 11], 7), search([], 1), search([1, 2], NaN));
console.log(asNumbers());
for (const word of words) {
  console.log(word | 0, word >>> 0, word & 15, word & -16, word ^ 5, word << 1, word >> 1, word % 4, Math.floor(word / 2));
}
console.log(holes.length, holes[3] % 3, parsed.k % 5, parsed.k >> 1);
