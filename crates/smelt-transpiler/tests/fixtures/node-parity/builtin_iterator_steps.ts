// The iterators of host objects are iterators too, not the list of what they
// yield, and a constant holding a built-in iterator is stepped directly.
const params = new URLSearchParams("a=1&b=2&a=3");
const names = params.keys();
console.log(names.next().value, names.next().value, [...names].join(), names.next().done);
const entries = params.entries();
const firstEntry = entries.next();
if (!firstEntry.done) console.log(firstEntry.value[0], firstEntry.value[1]);
for (const [name, value] of entries) console.log(name, value);
console.log([...params.values()].join("|"), Array.from(params.keys()).length);

const headers = new Headers({ "x-b": "2", "x-a": "1" });
const headerNames = headers.keys();
console.log(headerNames.next().value, headerNames.next().value, headerNames.next().done);
for (const [name, value] of headers.entries()) console.log(name, value);

const form = new FormData();
form.append("k", "v");
form.append("k", "w");
const formNames = form.keys();
formNames.next();
console.log([...formNames].join(), [...form.values()].join());

const matches = "a1b22c333".matchAll(/[a-z](\d+)/g);
const firstMatch = matches.next();
if (!firstMatch.done) console.log(firstMatch.value[0], firstMatch.value[1], firstMatch.value.index);
for (const match of matches) console.log(match[0], match.index);
console.log(matches.next().done);
console.log(Array.from("x1y2".matchAll(/\d/g), (match) => match[0]).join());

// The first element apart, the rest in a loop.
function sumAfterFirst(items: readonly number[]): number {
  const pairs = items.entries();
  const first = pairs.next();
  if (first.done) return 0;
  let sum = first.value[1] * 100;
  for (const [index, item] of pairs) {
    if (item < 0) continue;
    if (item > 50) break;
    sum += index * item;
  }
  return sum;
}
console.log(sumAfterFirst([]), sumAfterFirst([1]), sumAfterFirst([1, 2, -3, 4, 99, 5]));

// A throw out of the loop leaves the iterator where it was.
function stopAt(items: number[], stop: number): string {
  const values = items.values();
  try {
    for (const value of values) if (value === stop) throw new Error(`stop ${value}`);
  } catch (error) {
    const [next = -1] = values;
    return `${(error as Error).message}, then ${next}, then ${[...values].join()}`;
  }
  return "all";
}
console.log(stopAt([1, 2, 3, 4, 5], 2), "/", stopAt([1, 2], 2), "/", stopAt([1], 7));

// The same name later holds a generator, which a loop does close.
function* counted(limit: number): Generator<number> {
  try {
    for (let at = 0; at < limit; at++) yield at;
  } finally {
    console.log("closed");
  }
}
let source: IterableIterator<number> = [7, 8, 9].values();
source.next();
for (const value of source) {
  console.log("array", value);
  break;
}
console.log(source.next().value);
source = counted(3);
for (const value of source) {
  console.log("generator", value);
  break;
}
console.log(source.next().done);

// Delegating to one passes every value on.
function* twice(items: number[]): Generator<number> {
  yield* items.values();
  yield* items.keys();
}
console.log([...twice([5, 6])].join());

// An iterator spread into a call gives the arguments it has left.
function count(...items: number[]): string {
  return `${items.length}: ${items.join()}`;
}
const spreadFrom = [3, 9, 4].values();
spreadFrom.next();
console.log(Math.max(...spreadFrom), spreadFrom.next().done);
console.log(Math.max(...[3, 9, 4].values()), Math.min(0, ...new Set([5, -2])));
console.log(count(...[1, 2].values()), count(0, ...new Set([1, 1, 2])), count(...twice([7])));
function kinds(first: string, ...rest: unknown[]): string {
  return `${first}: ${rest.map((item) => typeof item).join()}`;
}
console.log(kinds("keys", ...["a", "b"].keys()), kinds("set", ...new Set(["x"]), 1));
const collected: number[] = [];
collected.push(...[1, 2].values(), ...new Set([3]).values());
console.log(collected.join(), String.fromCharCode(...[72, 105].values()));
