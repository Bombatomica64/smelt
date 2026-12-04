import { add, repeat, scale } from "./math.ts";
import { dropWhile, prop, size } from "./lists.ts";

function pipe<A, B>(data: A, f: (a: A) => B): B {
  return f(data);
}

// Data-first.
console.log(add(10, 5));
console.log(repeat("ab", 3));
console.log(scale(4, 2.5));
console.log(dropWhile([1, 2, 5, 1], (item) => item < 3).join(","));

// Data-last, called directly and through a pipe.
console.log(add(5)(10));
console.log(pipe(3, add(4)));
console.log(pipe("xy", repeat(2)));
console.log(pipe(8, scale(0.5)));
console.log(pipe(["a", "bb", "ccc"], dropWhile((item: string) => item.length < 2)).join(","));

// A dynamic value: the implementation reads a runtime key.
const record: Record<string, unknown> = { a: 1, b: "two" };
console.log(prop(record, "a"), prop(record, "b"));
console.log(pipe(record, prop("b")));
console.log(size("abc"), pipe("hello", size()));

// The function as a value has no overload to select: it is the implementation.
const adders = [add];
console.log(adders.length, typeof adders[0]);
