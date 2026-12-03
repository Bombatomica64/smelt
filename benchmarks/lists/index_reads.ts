// Index-heavy list benchmark for `[build] certified-bounds` (docs/certified-bounds.md).
//
// A forward sum, a reverse scan and an adjacent-pairs pass over a list of
// 10^6 numbers, ROUNDS times. With the flag on, every read below is proven in
// bounds and emitted as `xs.borrow()[i].clone()`; with it off, as the total
// `get(i).cloned().unwrap_or_else(..)`. Both builds and Node must print the
// same checksum. Measured by building the generated crate in release mode
// with and without the flag and timing alternating runs (procedure in
// docs/certified-bounds.md, "Measured").

const SIZE = 1000000;
const ROUNDS = 100;

function fill(): number[] {
  const xs: number[] = [];
  for (let i = 0; i < SIZE; i++) {
    xs.push((i * 7) % 1000);
  }
  return xs;
}

function forwardSum(xs: number[]): number {
  let s = 0;
  for (let i = 0; i < xs.length; i++) {
    s += xs[i];
  }
  return s;
}

function reverseScan(xs: number[]): number {
  let best = 0;
  for (let i = xs.length - 1; i >= 0; i--) {
    if (xs[i] > best) {
      best = xs[i];
    }
  }
  return best;
}

function adjacentPairs(xs: number[]): number {
  let rises = 0;
  for (let i = 0; i + 1 < xs.length; i++) {
    if (xs[i] < xs[i + 1]) {
      rises += 1;
    }
  }
  return rises;
}

function main(): void {
  const xs = fill();
  let checksum = 0;
  for (let round = 0; round < ROUNDS; round++) {
    checksum = (checksum + forwardSum(xs) + reverseScan(xs) + adjacentPairs(xs)) % 1000000007;
  }
  console.log(checksum);
}

main();
