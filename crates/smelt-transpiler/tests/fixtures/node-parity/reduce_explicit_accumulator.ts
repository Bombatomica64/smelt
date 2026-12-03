// `xs.reduce<U>(cb, initial)` folds a `U`: the explicit type argument, not
// the seed's own type, is the accumulator. `reduce<T | undefined>(.., undefined)`
// answered `undefined` for every list (the accumulator was typed `undefined`
// and `m === undefined` folded to `true`).
interface Comparable<T> {
  compareTo(other: T): number;
}
class Version implements Comparable<Version> {
  constructor(readonly major: number, readonly minor: number) {}
  compareTo(o: Version): number {
    return this.major - o.major || this.minor - o.minor;
  }
  toString(): string {
    return `${this.major}.${this.minor}`;
  }
}
function maxOf<T extends Comparable<T>>(xs: T[]): T | undefined {
  return xs.reduce<T | undefined>((m, x) => (m === undefined || x.compareTo(m) > 0 ? x : m), undefined);
}
function firstLong(words: string[]): string | null {
  return words.reduce<string | null>((found, w) => found ?? (w.length > 3 ? w : null), null);
}
function main(): void {
  const vs = [new Version(1, 2), new Version(1, 10), new Version(0, 9)];
  console.log(String(maxOf(vs)));
  console.log(maxOf<Version>([]));
  console.log(firstLong(["a", "bb", "cccc", "ddddd"]), firstLong(["x"]));
  const total = [1, 2, 3].reduce<number | string>((acc, n) => (typeof acc === "number" ? acc + n : acc), 0);
  console.log(total);
}

main();
