// A number exactly halfway between its two shortest texts prints the one with
// the even last digit (ECMA-262 `Number::toString`), unless only the other one
// reads back as the number, which happens at a power of two.

const ties: number[] = [
  562949953421312.25, 562949953421312.75, -562949953421312.25,
  201728788855816.625, 1190881154739941.25, 243765813951479.125,
  2 ** -24, 2 ** -44, 0.1 + 0.2, 1 / 3,
];
for (const value of ties) {
  const erased: unknown = value;
  console.log(value, String(value), `${value}`, String(erased), JSON.stringify([value]), value.toExponential());
}
console.log(`${562949953421312.25}`);

let digest = 0;
let state = 0x2545f491;
for (let i = 0; i < 20000; i++) {
  state ^= state << 13;
  state ^= state >>> 17;
  state ^= state << 5;
  // A 53-bit integer over a small power of two: many of these are ties.
  const high = 1048576 + ((state >>> 0) % 1048576);
  const value = (high * 4294967296 + (Math.imul(state, 1597334677) >>> 0)) / 2 ** (1 + (i % 24));
  const text = String(value);
  for (let at = 0; at < text.length; at++) {
    digest = (Math.imul(digest, 31) + text.charCodeAt(at)) | 0;
  }
}
console.log(digest);
