import {
  count,
  fold,
  foldAsync,
  guarded,
  isBlank,
  isSame,
  largest,
  mapTo,
  pairOf,
  sum,
  total,
  without,
} from "./calls.ts";

// An overload that promises more than the body returns: an empty bigint list
// sums to the NUMBER 0, through the overload and through the data-last form.
const none: bigint[] = [];
console.log(sum([1, 2, 3]), sum([1n, 2n]), String(sum(none)), typeof sum(none));
console.log(typeof sum()(none), typeof sum([5n]), typeof sum([]));

// Recursion through the function's own overloads.
console.log(total([1, 2, 3, 4]), total([1, 2, 3, 4], 2), total([]));

// Nested generic calls, each at its own types.
const nested = pairOf(pairOf(1, "a"), pairOf(true, pairOf("x", 2)));
console.log(nested[0][1], nested[1][0], nested[1][1][1] + 1);
console.log(
  fold(
    mapTo(mapTo([1, 2, 3], (n) => String(n * 10)), (s) => s.length),
    (acc, n) => acc + n,
    0,
  ),
);
console.log(pairOf(mapTo((s: string) => s.toUpperCase())(["a", "b"]))(1)[0]);

// Only the callback's annotation names the item type.
const addAll = fold((acc, n: number) => acc + n, 0);
console.log(addAll([1, 2, 3]));

// A callback typed `void` still returns its value, which the list holds.
const quiet: (n: number) => void = (n) => n;
console.log(mapTo([1, 3], quiet).length);

// An iterable object literal where an array or an iterable is taken.
console.log(
  count({
    *[Symbol.iterator]() {
      yield 1;
      yield 2;
    },
  }),
  count([1, 2, 3]),
);

// Object literals of different shapes, compared by reference.
const kept = without([{ a: 1 }, { b: 2 }], [{ a: 1 }]);
console.log(JSON.stringify(kept), "b" in kept[0]!);

// Two arguments of one `T` whose literals differ.
const inner = { n: 1 };
console.log(isSame({ inner }, { inner: { n: 1 } }), isSame(inner, inner), isSame(null, null));

// Extra arguments passed through.
const tail = guarded(
  (n: number, limit: number) => n > limit,
  (n: number, limit: number) => n - limit,
);
console.log(tail(5, 2), tail(1, 2), guarded(9, (n, k: number) => n > k, (n, k) => n * k, 3));

// One body per argument type, some comparing two types that are never equal.
console.log(isBlank(5n), isBlank(5), isBlank(true), isBlank("x"), isBlank(""), isBlank({ a: 1 }));

// Overloads that do not say the answer may be missing.
const numbers: number[] = [];
const words: string[] = [];
console.log(largest([3, 9, 4]), largest(numbers) === undefined, largest(numbers));
console.log(largest(["a", "bcd"], (w) => w.length), largest(words, (w) => w.length) === undefined);
const folded = await foldAsync(numbers, async (a, b) => a + b);
console.log(folded === undefined, folded, await foldAsync([1, 2, 3], async (a, b) => a + b));
console.log(await foldAsync([1, 2], async (a, b) => a + b, "x"));
