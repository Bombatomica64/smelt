// A function hands the list it was given to one that takes a wider list and
// writes to it: from a `try`, to a callee that throws, and to one that does both.
function put(xs: unknown[], value: unknown): void {
  xs.push(value);
}
function fill(xs: unknown[], value: unknown): number {
  xs.push(value);
  if (xs.length > 2) {
    throw new RangeError("full");
  }
  return xs.length;
}
function addAll<T>(xs: T[], value: T): number {
  xs.push(value);
  if (xs.length > 2) {
    throw new RangeError("full");
  }
  return xs.length;
}
function inTry(xs: number[]): number {
  try {
    put(xs, 3);
    return xs.length;
  } catch {
    return -1;
  }
}
function throwing(xs: number[]): number {
  return fill(xs, 3) + xs.length;
}
function both(xs: number[]): string {
  try {
    return `ok ${fill(xs, 3)} ${xs.length}`;
  } catch (error) {
    return `${(error as Error).name} ${xs.length}`;
  }
}
function generic(xs: number[]): string {
  try {
    return `ok ${addAll(xs, 3)} ${xs.length}`;
  } catch (error) {
    return `${(error as Error).name} ${xs.length}`;
  }
}

const a = [1];
console.log(inTry(a), a.join());
console.log(throwing([1]), both([1]), both([1, 2]), generic([1]), generic([1, 2]));
const b = [1, 2];
try {
  throwing(b);
} catch (error) {
  console.log((error as Error).message, b.join());
}
