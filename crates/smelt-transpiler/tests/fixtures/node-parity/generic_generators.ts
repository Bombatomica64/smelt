// Generators of a type parameter: a `yield` hands the value to the caller as it
// is, so the function stays generic.
function* each<T>(items: readonly T[]): Generator<T> {
  for (const item of items) yield item;
}
console.log([...each([1, 2])].join(), [...each(["a", ""])].length, [...each([null, undefined, 0])]);

// What the caller sends back is of its own type.
function* until<T>(items: T[], limit: number): Generator<T, number, boolean | undefined> {
  let taken = 0;
  for (const item of items) {
    if (taken++ === limit) return -1;
    if (yield item) return taken;
  }
  return taken;
}
const steps = until(["a", "b", "c"], 2);
console.log(steps.next(), steps.next(false), steps.next());
const stopped = until([1, 2], 5);
console.log(stopped.next(), stopped.next(true));

// A yielded object is the caller's own object.
const shared = [{ n: 1 }, { n: 2 }];
for (const item of each(shared)) item.n *= 10;
console.log(shared.map((item) => item.n).join());

// Lists of the parameter, and one generator inside another.
function* chunks<T>(items: T[], size: number): Generator<T[]> {
  for (let start = 0; start < items.length; start += size) yield items.slice(start, start + size);
}
function* twice<T>(items: T[]): Generator<T> {
  yield* each(items);
  yield* items;
}
console.log(JSON.stringify([...chunks([1, 2, 3], 2)]), JSON.stringify([...chunks(["a"], 2)]));
console.log([...twice(["x", "y"])].join(""), [...twice([true])].length);

// A list yielded as a list of unknown values is still the caller's list.
function* loose<T>(items: T[]): Generator<unknown[]> {
  yield items;
  yield items.concat(items);
}
const own: (string | number)[] = [1];
for (const given of loose(own)) given.push("late");
console.log(own);

// The parameter goes out and comes back in.
function* echo<T>(first: T): Generator<T, T, T> {
  const second = yield first;
  const third = yield second;
  return third;
}
const talk = echo<number | string>(1);
console.log(talk.next("dropped").value, talk.next("two").value, talk.next(3));

// A caller that stops early runs the `finally`.
function* guarded<T>(items: T[], log: string[]): Generator<T> {
  try {
    for (const item of items) yield item;
  } finally {
    log.push("closed");
  }
}
const log: string[] = [];
for (const item of guarded([1, 2, 3], log)) if (item === 2) break;
console.log(log.join());
