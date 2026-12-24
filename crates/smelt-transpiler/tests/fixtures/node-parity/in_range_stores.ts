// Stores whose index is proven in range by the length a list was made with, by
// the counter of a loop beside it, by the middle of two bounds or by a
// remainder, and stores and lengths that look like them and are not. A length
// is printed as it was given, so one that became an integer too early shows.
function show(xs: (number | string | undefined)[]): string {
  let out = `${xs.length}|`;
  for (const x of xs) out += `${x},`;
  return out;
}

function attempt(name: string, run: () => string): void {
  let text = "";
  try {
    text = run();
  } catch (error) {
    text = error instanceof RangeError ? "RangeError" : "other";
  }
  console.log(name, text);
}

// The list has `n` elements, so `n` is a whole number after it is made.
function upTo(n: number, skip: number): string {
  const out = new Array<number>(n);
  for (let i = 0; i < n; i++) out[i] = i === skip ? -1 : i * 2;
  return `${show(out)} ${n} ${Object.is(n, -0)}`;
}

function downFrom(n: number): string {
  const out = new Array<number>(n);
  for (let i = n - 1; i >= 0; i--) out[i] = i / 2;
  return show(out);
}

function halfFilled(n: number, wanted: boolean): string {
  const out = new Array<string>(n);
  for (let i = 0; i < n; i++) {
    if (wanted) out[i] = `v${i}`;
    else out[i] = "none";
  }
  return show(out);
}

// `n` is read before the list is made, and inside the handler.
function caught(n: number): string {
  let out: number[] = [];
  const twice = n * 2;
  try {
    out = new Array<number>(n);
    for (let i = 0; i < n; i++) out[i] = twice;
  } catch {
    return `caught ${n} ${twice}`;
  }
  return `${show(out)} ${n}`;
}

// `n` is no longer the length when the loop reads it.
function changed(n: number): string {
  const out = new Array<number>(n);
  n = n + 1.5;
  for (let i = 0; i < n; i++) out[i] = i;
  return `${show(out)} ${n}`;
}

// `Array.from` rounds the length, so `n` may still be a fraction.
function rounded(n: number): string {
  const out: number[] = Array.from({ length: n }, () => 0);
  for (let i = 0; i < n; i++) out[i] = i + 1;
  return `${show(out)} ${n}`;
}

// The list is cut after it is made.
function cut(n: number): string {
  const out = new Array<number>(n);
  out.length = 1;
  for (let i = 0; i < n; i++) out[i] = i;
  return show(out);
}

// `kept` never passes `i`.
function compact(xs: number[], least: number): string {
  let kept = 0;
  for (let i = 0; i < xs.length; i++) {
    if (xs[i] >= least) xs[kept++] = xs[i];
  }
  const all = show(xs);
  xs.length = kept;
  return `${all} ${show(xs)} ${kept}`;
}

function without(xs: string[], gone: string): string {
  const out = new Array<string>(xs.length);
  let count = 0;
  for (let i = 0; i < xs.length; i++) {
    if (xs[i] !== gone) {
      out[count] = xs[i];
      count += 1;
    }
  }
  out.length = count;
  return show(out);
}

// Two steps a round: `at` passes the length.
function outrun(xs: number[]): string {
  let at = 0;
  const rounds = xs.length;
  for (let i = 0; i < rounds; i++) {
    xs[at++] = 10 + i;
    if (i > 0) at++;
  }
  return `${show(xs)} ${at}`;
}

// A step of any number, so `at` may be a fraction.
function strided(xs: number[], step: number): string {
  let at = 0;
  for (let i = 0; i < xs.length; i++) {
    if (at < xs.length) xs[at] = 9;
    at += step;
  }
  return `${show(xs)} ${at}`;
}

function lowerBound(xs: number[], wanted: number): number {
  let low = 0;
  let high = xs.length;
  while (low < high) {
    const middle = Math.floor((low + high) / 2);
    if (xs[middle] < wanted) low = middle + 1;
    else high = middle;
  }
  return low;
}

function find(xs: number[], wanted: number): number {
  let low = 0;
  let high = xs.length - 1;
  while (low <= high) {
    const middle = Math.trunc((low + high) / 2);
    if (xs[middle] === wanted) return middle;
    if (xs[middle] < wanted) low = middle + 1;
    else high = middle - 1;
  }
  return -1;
}

function shifted(xs: number[], wanted: number): number {
  let low = 0;
  let high = xs.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (xs[middle] < wanted) low = middle + 1;
    else high = middle;
  }
  return low;
}

// JavaScript wraps the sum before it shifts it.
function wrapped(low: number, high: number): number {
  return (low + high) >> 1;
}

function ring(size: number, count: number): string {
  const slots: number[] = [];
  for (let i = 0; i < size; i++) slots.push(0);
  if (slots.length === 0) return "empty";
  for (let i = 0; i < count; i++) slots[i % slots.length] = i;
  return show(slots);
}

// The list may be empty: the index is NaN, and the store is no element.
function unguarded(size: number): string {
  const slots: number[] = [];
  for (let i = 0; i < size; i++) slots.push(0);
  let read = "";
  for (let i = 0; i < 3; i++) read += `${slots[i % slots.length]},`;
  return read;
}

// The value reads the list that it is stored into.
function sum(xs: number[]): number {
  let total = 0;
  for (const x of xs) total += x;
  return total;
}

function totals(xs: number[]): string {
  for (let i = 0; i < xs.length; i++) xs[i] = sum(xs);
  return show(xs);
}

function lastBesides(xs: number[]): string {
  for (let i = 0; i < xs.length; i++) xs[i] = xs[xs.length - 1] + xs[i];
  return show(xs);
}

// The value makes the list shorter, then the store appends or lands in it.
function popped(xs: number[]): string {
  for (let i = 0; i < xs.length; i++) xs[i] = xs.pop() ?? -1;
  return show(xs);
}

// Two names for one list, and a list of lists.
function shared(xs: number[]): string {
  const other = xs;
  for (let i = 0; i < xs.length; i++) xs[i] = other[i] + 1;
  return `${show(other)} ${other === xs}`;
}

function table(rows: number, columns: number): string {
  const out = new Array<number[]>(rows);
  for (let r = 0; r < rows; r++) {
    const row = new Array<number>(columns);
    for (let c = 0; c < columns; c++) row[c] = r * columns + c;
    out[r] = row;
  }
  return out.map((row) => show(row)).join(" ");
}

for (const n of [0, 1, 4]) {
  attempt("upTo", () => upTo(n, 1));
  attempt("downFrom", () => downFrom(n));
  attempt("halfFilled", () => halfFilled(n, n > 1));
  attempt("caught", () => caught(n));
  attempt("changed", () => changed(n));
  attempt("cut", () => cut(n + 1));
}
for (const n of [-0, 2.5, -1, NaN, Infinity, 4294967296]) {
  attempt("upTo", () => upTo(n, 1));
  attempt("downFrom", () => downFrom(n));
  attempt("halfFilled", () => halfFilled(n, true));
  attempt("caught", () => caught(n));
  attempt("changed", () => changed(n));
}
for (const n of [0, 2, 2.5]) attempt("rounded", () => rounded(n));

console.log(compact([5, 1, 7, 2, 9], 5), compact([], 1), compact([1], 5));
console.log(without(["a", "b", "a", "c"], "a"), without([], "a"));
console.log(outrun([1, 2, 3]), outrun([]));
console.log(strided([1, 2, 3], 1), strided([1, 2, 3], 2), strided([1, 2, 3], 0));

const sorted = [1, 3, 3, 5, 8, 13];
for (const wanted of [0, 1, 3, 4, 13, 14]) {
  console.log(lowerBound(sorted, wanted), find(sorted, wanted), shifted(sorted, wanted));
}
console.log(lowerBound([], 1), find([], 1), shifted([], 1), wrapped(2147483647, 1), wrapped(2147483646, 1));

console.log(ring(0, 3), ring(1, 3), ring(3, 7), unguarded(0), unguarded(2));
console.log(totals([1, 2, 3]), totals([]), lastBesides([1, 2, 3]), popped([1, 2, 3, 4]), popped([1]));
console.log(shared([1, 2]), table(2, 3), table(0, 3));
