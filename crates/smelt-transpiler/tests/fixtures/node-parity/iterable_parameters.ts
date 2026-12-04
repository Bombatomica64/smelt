// A parameter typed `Iterable<T>` receives the iterable itself, iterated
// lazily: an infinite generator works, the producer's side effects interleave
// with the consumer's as in Node, and iterating the parameter again starts a
// new iteration (an array restarts, a generator stays exhausted). Arrays,
// sets, maps, strings, generators, classes with `[Symbol.iterator]()` and
// other iterables all pass, and every consumer reads it.
function take(xs: Iterable<number>, n: number): number[] {
  const out: number[] = [];
  if (n <= 0) return out;
  for (const x of xs) {
    console.log("take got", x);
    out.push(x);
    if (out.length >= n) break;
  }
  return out;
}

function* naturals(): Generator<number> {
  let i = 0;
  try {
    while (true) {
      console.log("produce", i);
      yield i++;
    }
  } finally {
    console.log("naturals closed");
  }
}

function twice(xs: Iterable<string>): string {
  let first = "";
  for (const x of xs) first += x;
  let second = "";
  for (const x of xs) second += x;
  return first + "|" + second;
}

function consumers(xs: Iterable<number>): void {
  console.log([...xs].join(","));
  console.log(Array.from(xs).length, new Set(xs).size);
  const [a, b] = xs;
  console.log(a, b);
}

class Countdown {
  constructor(private from: number) {}
  *[Symbol.iterator](): Iterator<number> {
    for (let i = this.from; i > 0; i--) yield i;
  }
}

function sumOf(xs: Iterable<number>): number {
  let total = 0;
  for (const x of xs) total += x;
  return total;
}

// An iterable returned, kept, and passed on.
function evens(limit: number): Iterable<number> {
  const out: number[] = [];
  for (let i = 0; i < limit; i += 2) out.push(i);
  return out;
}
function forward(xs: Iterable<number>): number {
  return sumOf(xs);
}

function* delegate(xs: Iterable<number>): Generator<number> {
  yield* xs;
}

function pairs(entries: Iterable<[string, number]>): string {
  const parts: string[] = [];
  for (const [k, v] of entries) parts.push(k + "=" + v);
  return parts.join("&");
}

console.log(take(naturals(), 3).join(","));
console.log(twice(["a", "b"]), twice(new Set(["x", "y"])), twice("hé"));
const gen = (function* (): Generator<string> {
  yield "g";
  yield "h";
})();
console.log(twice(gen));
consumers([4, 5, 6]);
consumers(new Set([7, 8]));
console.log(sumOf(new Countdown(4)), sumOf([1, 2, 3]));
const kept = evens(7);
console.log(sumOf(kept), sumOf(kept), forward(kept));
console.log([...delegate(new Set([9, 10]))].join(","));
console.log(pairs(new Map([["a", 1], ["b", 2]])), pairs([["c", 3]]));
const live = [1, 2];
let pushed = false;
for (const x of take(live, 0)) console.log(x);
console.log(
  take(
    (function* (): Generator<number> {
      for (const x of live) {
        if (!pushed) {
          pushed = true;
          live.push(3);
        }
        yield x;
      }
    })(),
    5,
  ).join(","),
);
console.log(sumOf(new Uint8Array([200, 55, 1])), sumOf(new Float64Array([0.5, 0.25])));
function firstOf<T>(xs: Iterable<T>): T | undefined {
  for (const x of xs) return x;
  return undefined;
}
function countAll(xs: Iterable<unknown>): number {
  let n = 0;
  for (const _ of xs) n++;
  return n;
}
console.log(firstOf(naturals()), firstOf(["p", "q"]), firstOf(new Set<boolean>()));
console.log(countAll([1, "a", true]), countAll(new Set([1, 2])), countAll("abc"));
// Arguments are evaluated left to right, before the body reads the iterable.
const order: string[] = [];
function tagged(name: string, values: number[]): number[] {
  order.push(name);
  return values;
}
function taggedNumber(name: string, value: number): number {
  order.push(name);
  return value;
}
function sumFrom(xs: Iterable<number>, start: number): number {
  let total = start;
  for (const x of xs) total += x;
  return total;
}
console.log(sumFrom(tagged("xs", [1, 2]), taggedNumber("start", 10)), order.join(","));
// The array is read when the loop runs, not when the call is made: a push
// between the call and the loop is seen.
function readAfter(xs: Iterable<number>, before: () => void): number[] {
  before();
  const out: number[] = [];
  for (const x of xs) out.push(x);
  return out;
}
const growing = [1, 2];
console.log(readAfter(growing, () => growing.push(3)).join(","));
// A generic slot fed an infinite mapped generator stops after `k` items and
// closes the source (its `finally` runs).
function* mapEach<A, B>(xs: Iterable<A>, f: (a: A) => B): Generator<B> {
  for (const x of xs) yield f(x);
}
function firstK<T>(xs: Iterable<T>, k: number): T[] {
  const out: T[] = [];
  for (const x of xs) {
    if (out.length >= k) break;
    out.push(x);
  }
  return out;
}
console.log(firstK(mapEach(naturals(), (n) => "n" + n), 2).join(","));
// An unannotated object literal with a `[Symbol.iterator]()` member is an
// iterable: a hand-written iterator, a generator method, and one reading
// `this`. Each is iterated by its member, never by its keys.
const three = {
  [Symbol.iterator]() {
    let i = 0;
    return { next: () => (i < 3 ? { value: ++i, done: false } : { value: 0, done: true }) };
  },
};
const pair = {
  *[Symbol.iterator]() {
    yield 7;
    yield 8;
  },
};
const upTo = {
  limit: 3,
  *[Symbol.iterator]() {
    for (let i = 0; i < this.limit; i++) yield i;
  },
};
console.log(sumOf(three), sumOf(pair), sumOf(upTo));
for (const x of three) console.log("three", x);
for (const x of pair) console.log("pair", x);
upTo.limit = 2;
for (const x of upTo) console.log("upTo", x);
console.log(firstK(three, 2).join(","), firstK(pair, 5).join(","));
// Returned, stored in an array or aliased, such a literal stays iterable, and
// its symbol-keyed member is no enumerable key.
function makePair() {
  return {
    *[Symbol.iterator]() {
      yield 1;
      yield 2;
    },
  };
}
for (const x of makePair()) console.log("made", x);
const listed = [pair];
for (const x of listed[0]) console.log("listed", x);
const aliased = upTo;
console.log(sumOf(aliased), Object.keys(pair).length, Object.keys(upTo).join(","));
// A declared type with one member under `[Symbol.iterator]` is a record of it.
type Steps = { [Symbol.iterator]: () => Iterator<number> };
function* fourFive(): Iterator<number> {
  yield 4;
  yield 5;
}
const steps: Steps = { [Symbol.iterator]: fourFive };
console.log(sumOf(steps), firstK(steps, 1).join(","));
for (const x of steps) console.log("steps", x);
// A callback taking an Iterable<number> passed where a generic callee's
// erased Iterable<T> parameter is: the thunk's generator is re-typed per call.
function sumWith<T>(xs: T[], cb: (v: Iterable<T>) => number): number { return cb(xs); }
console.log(sumWith([1, 2, 3], (v: Iterable<number>) => { let s = 0; for (const x of v) s += x; return s; }));
