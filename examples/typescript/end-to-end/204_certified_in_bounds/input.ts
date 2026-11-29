// Certified in-bounds list reads (`[build] certified-bounds = true`).
//
// With the flag on, every read below that a hand port would write as `xs[i]`
// is proven in bounds by a linear fact whose Farkas certificate the compiler
// re-checks (`!inb` in `expected.certified.mir`), and is emitted as
// `xs.borrow()[i].clone()` (`expected.certified.rs`). The negative controls
// must stay total reads: a run exists where the index is out of range, or the
// analysis cannot rule one out. Output is the same with the flag on and off,
// and is diffed against Node.

function sum(xs: number[]): number {
  let s = 0;
  for (let i = 0; i < xs.length; i++) {
    s += xs[i];
  }
  return s;
}

function reversed(xs: string[]): string {
  let out = "";
  for (let i = xs.length - 1; i >= 0; i--) {
    out += xs[i];
  }
  return out;
}

function adjacentProducts(xs: number[]): number {
  let t = 0;
  for (let i = 0; i + 1 < xs.length; i++) {
    t += xs[i] * xs[i + 1];
  }
  return t;
}

function labels(): string[] {
  const out: string[] = [];
  const row = [10, 20, 30];
  for (let i = 0, len = row.length; i < len; i++) {
    out.push(`#${row[i]}`);
  }
  return out;
}

// Negative control: `i <= xs.length` reads one past the end.
function inclusive(xs: number[]): number {
  let s = 0;
  for (let i = 0; i <= xs.length; i++) {
    const v = xs[i];
    s += v === undefined ? 100 : v;
  }
  return s;
}

// Negative control: the callback shrinks the list between guard and read;
// the second read is past the end and answers `undefined`.
function withCallback(xs: number[], f: () => void): string {
  const seen: string[] = [];
  for (let i = 0; i < xs.length; i++) {
    f();
    seen.push(String(xs[i]));
  }
  return seen.join(",");
}

// Negative control: an alias shrinks the list between guard and read; the
// second read is past the end.
function viaAlias(xs: number[]): string {
  const ys = xs;
  const seen: string[] = [];
  for (let i = 0; i < xs.length; i++) {
    ys.pop();
    ys.pop();
    seen.push(String(xs[i]));
  }
  return seen.join(",");
}

// Negative control: a fractional bound.
function upTo(xs: number[], n: number): number {
  let s = 0;
  for (let i = 0; i < n; i++) {
    const v = xs[i];
    s += v === undefined ? 1000 : v;
  }
  return s;
}

console.log(sum([1, 2, 3, 4]));
console.log(reversed(["a", "b", "c"]));
console.log(adjacentProducts([1, 2, 3, 4]));
console.log(labels().join(" "));
console.log(inclusive([5, 6]));
const shrinking = [1, 2, 3, 4];
console.log(withCallback(shrinking, () => { shrinking.pop(); shrinking.pop(); }));
console.log(viaAlias([7, 8, 9, 10]));
console.log(upTo([1, 2, 3], 2.5));
