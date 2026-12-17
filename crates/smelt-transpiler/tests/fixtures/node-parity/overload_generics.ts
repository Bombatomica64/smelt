// Overloads whose type parameters a caller supplies only through a callback,
// through the context of a data-last call, or through a value forwarded to a
// generic implementation. See `overload_generics` in `node_parity_tests.rs`.
import {
  dropWhile,
  fold,
  groupBy,
  inspect,
  isSame,
  joined,
  labelOf,
  mapTo,
  shout,
  slotOf,
  splitWhen,
  steps,
} from "./generics.ts";

// The callback is the only evidence of T in a data-last call.
const small = dropWhile((value: number) => value < 3);
console.log(small([1, 2, 3, 1]), small([]));
console.log(dropWhile([1, 5, 2], (value) => value < 3));
const words = dropWhile((value: string, index) => index < 1 || value === "b");
console.log(words(["a", "b", "c"]), dropWhile(["x", "y"], () => true));

// U comes from what the callback returns.
console.log(mapTo([1, 2], (value) => `#${value}`));
console.log(mapTo((value: string) => value.length)(["a", "bcd"]));
console.log(mapTo([{ id: 1 }, { id: 2 }], ({ id }) => ({ id, even: id % 2 === 0 })));

// The returned callable crosses two ABIs: a list, a bare value, a pair.
const halves = splitWhen((value: number) => value > 2);
console.log(halves([1, 2, 3, 1]), halves([0]));
console.log(splitWhen(["a", "b"], (value) => value === "b"));
const seen: number[] = [];
const watch = inspect((value: number) => {
  seen.push(value);
});
console.log(watch(7), watch(-0), seen);
console.log(inspect({ name: "n" }, (value) => console.log(value.name)));

// A bare T forwarded to the generic implementation.
console.log(slotOf([10, 20, 30], 25), slotOf(5)([10, 20]), slotOf(["a", "c"], "b"));
console.log(isSame(1, 1), isSame("a")("b"), isSame(Number.NaN)(Number.NaN));

// Only an annotation inside the callback names T; used as a module constant.
const total = fold((sum, item: number) => sum + item, 0);
console.log(total([1, 2, 3]), total([]));
console.log(fold(["a", "b"], (text, item, index) => `${text}${index}${item}`, ">"));
console.log(
  Object.entries(groupBy(["one", "two", "three"], (word) => `${word.length}`)).map(
    ([key, group]) => `${key}:${group.join("|")}`,
  ),
);

// An object literal is the options interface its parameter declares.
console.log(steps(0, 3), steps(0, { end: 10, step: 5 }), steps({ end: 4, step: 2 })(0));
console.log(steps(2)(0), steps(1, { end: 3 }));

// A constrained parameter the signature no longer mentions.
console.log(shout("abc"), shout()("x"), labelOf({ id: 3 }), joined(["a", "b"], "-"));
