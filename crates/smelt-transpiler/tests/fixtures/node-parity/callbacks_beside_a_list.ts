// A list of callbacks, and one that may be absent, given beside a list the callee
// writes at another element type.
type Test<T> = (item: T) => boolean;
function sift<T>(items: T[], extra: T, tests: Test<T>[]): number {
  items.push(extra);
  let kept = 0;
  for (const item of items) if (tests.every((test) => test(item))) kept += 1;
  return kept;
}
function sifted<T>(items: T[], extra: T, tests: Test<T>[], last?: Test<T>): number {
  const kept = sift(items, extra, tests);
  return last && last(items[0]) ? kept + 100 : kept;
}
const mixed: (string | number)[] = ["a", 1];
const words: Test<string | number>[] = [(item) => typeof item === "string"];
console.log(sift(mixed, "b", words), mixed.join(), words.length);
console.log(sifted(mixed, 2, words, (item) => item === "a"), mixed.join());
console.log(sifted(mixed, 3, words), mixed.join());
const loose: unknown[] = [1, "x"];
const any: Test<unknown>[] = [(item) => item !== 1];
console.log(sift(loose, null, any), loose.length, any.length);
const numbers = [1, 2, 3];
const big: Test<number>[] = [(item) => item > 1];
console.log(sift<number>(numbers, 4, big), numbers.join());
