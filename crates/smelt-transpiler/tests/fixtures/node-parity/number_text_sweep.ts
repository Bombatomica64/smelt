// The text of numbers over the whole range of a double: the edges one by one,
// the sweeps as a checksum of every text and a few of them in full.

const edges: number[] = [
  0, -0, 1, -1, 0.1, 0.2 + 0.1, 100, 123456789, 1.5, -2.25,
  999999999999999900000, 1e20, 1e21, -1e21, 1.2e21, 123456789012345680000,
  0.000001, 0.0000012, 9.999999e-7, 1e-7, -1.5e-7,
  9007199254740991, 9007199254740992, 9007199254740994, 18014398509481984,
  5e-324, 1e-323, 2.225073858507201e-308, 2.2250738585072014e-308, 1.7976931348623157e308,
  562949953421312.25, 562949953421312.75, 5e-8, 2 ** -24, 2 ** 70,
  NaN, Infinity, -Infinity,
];
for (const value of edges) {
  console.log(value, String(value), `${value}`, "" + value, JSON.stringify(value));
}

// One text folded into a checksum: a wrong, missing or extra character shows.
function fold(sum: number, text: string): number {
  let next = sum;
  for (let i = 0; i < text.length; i++) {
    next = (next * 31 + text.charCodeAt(i)) % 4294967291;
  }
  return (next * 31 + 10) % 4294967291;
}

function sweep(name: string, count: number, at: (index: number) => number): void {
  let sum = 0;
  for (let i = 0; i < count; i++) {
    const text = String(at(i));
    sum = fold(sum, text);
    if (i % Math.ceil(count / 4) === 1) console.log(name, i, text);
  }
  console.log(name, count, sum);
}

sweep("powers of two", 2098, (i) => 2 ** (i - 1074));
sweep("tenths", 20000, (i) => i / 10);
sweep("decimals around 1e-7 and 1e21", 4000, (i) => (i % 2 === 0 ? i * 1e-9 : i * 1e18));
sweep("integers past 2^53", 20000, (i) => 9007199254740992 + i * 4099);
sweep("halfway", 20000, (i) => 562949953421312 + i * 7 + 0.25 + (i % 2) * 0.5);

// Random bit patterns: every exponent, subnormals included.
const words = new Uint32Array(2);
const double = new Float64Array(words.buffer);
let state = 706;
function next(): number {
  state = (state * 48271) % 2147483647;
  return state;
}
sweep("random bits", 40000, () => {
  words[0] = next() * 2 + (next() % 2);
  words[1] = next() * 2 + (next() % 2);
  return double[0];
});
sweep("subnormals", 5000, () => {
  words[0] = next() * 2;
  words[1] = next() % 1048576;
  return double[0];
});
