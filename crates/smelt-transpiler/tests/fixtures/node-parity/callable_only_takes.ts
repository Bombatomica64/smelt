// A call that hands back a function which only TAKES `T` (`(object: T) =>
// boolean`), from arguments mentioning no `T`, fabricates no `T` value, so
// the caller keeps `T`. A function that RETURNS a `T` could, so it does not.

function always<T, R>(answer: unknown): (object: T) => R;
function always<T, R>(answer: unknown): (object: T) => R {
  return function (_object: T) {
    return answer as R;
  };
}

function countMatching<T>(items: T[], test: (item: T) => boolean): number {
  let n = 0;
  for (const item of items) {
    if (test(item)) n++;
  }
  return n;
}

function countWith<T>(items: T[], predicate: ((item: T) => boolean) | boolean): string {
  if (typeof predicate === "function") return countMatching(items, predicate) + "/fn";
  return countMatching(items, always(predicate)) + "/const";
}

// Negative: `() => T` handed back from a `T`-free argument would fabricate a
// `T` for the caller.
function make<T, R>(answer: unknown): () => R;
function make<T, R>(answer: unknown): () => R {
  return function () {
    return answer as R;
  };
}

function firstOr<T>(items: T[], fallback: (() => T) | boolean): T | boolean {
  if (typeof fallback === "function") return items.length > 0 ? items[0] : fallback();
  const produce: () => T = make(fallback);
  return items.length > 0 ? items[0] : produce();
}

console.log(countWith([{ a: 1 }, 2, { b: 2 }], true), countWith([1, 5], false), countWith([1, 5, 9], (n) => n > 2));
console.log(firstOr([1], true), firstOr<number>([], () => 7), firstOr<number>([], false));
