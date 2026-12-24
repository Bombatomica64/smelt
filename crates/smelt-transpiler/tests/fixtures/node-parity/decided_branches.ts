// Each group pairs a branch whose test has one answer with the live one that
// looks like it.

// A guard on a function's type: never taken, so nothing it throws can be caught.
function twice(f: (n: number) => number): (n: number) => number {
  if (typeof f !== "function") {
    throw new TypeError("callback refused");
  }
  return (n) => f(f(n));
}

// A list is never falsy, an empty string and zero are.
function firstOf(xs: string[]): string {
  if (!xs) return "no list";
  if (xs.length === 0) return "empty list";
  const head = xs[0];
  if (!head) return "falsy head";
  return head;
}

function zeroOrMore(n: number): string {
  if (!n) return "falsy";
  return "truthy";
}

// A length is never absent; a number read past the end is.
function lengthOrHole(xs: number[], at: number): string {
  if (xs.length == null) return "no length";
  if (xs.length === undefined) return "undefined length";
  const x = xs[at];
  if (x === undefined) return "hole";
  if (x == null) return "nullish";
  if (x !== x) return "NaN";
  return `number ${x}`;
}

// The length of a list that may be missing.
function maybeLength(xs?: string[]): string {
  const n = xs?.length;
  if (n === undefined) return "no list";
  return `length ${n}`;
}

// A row past the end is `undefined`, whatever the element type says.
function rowOf(grid: number[][], at: number): string {
  const row = grid[at];
  if (row === undefined) return "no row";
  if (!row) return "falsy row";
  return `row of ${row.length}`;
}

function nameAt(names: string[], at: number): string {
  const name = names[at];
  return name === undefined ? "no name" : `name ${name}`;
}

// `null` hidden by an assertion, and arriving through `any`.
function labelOf(value: unknown): string {
  const text = value as string | null;
  if (text === null) return "null";
  return `text ${text}`;
}

function anyOf(value: any): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  if (!value) return "falsy";
  return "present";
}

// One test for both absences, and one for each.
function absence(value: string[] | null | undefined): string {
  if (value === null) return "null";
  if (value === undefined) return "undefined";
  return `list ${value.length}`;
}

function eitherAbsence(value: string[] | null | undefined): string {
  if (value == null) return "absent";
  if (!value) return "falsy";
  return `list ${value.length}`;
}

// Infinite loops: the exit test is on a literal, and stays.
function untilFound(xs: number[], wanted: number): number {
  let i = 0;
  while (true) {
    if (i >= xs.length) return -1;
    if (xs[i] === wanted) break;
    i++;
  }
  return i;
}

function nestedLoops(limit: number): number {
  let total = 0;
  outer: for (;;) {
    for (;;) {
      total++;
      if (total % 3 === 0) continue outer;
      if (total > limit) break outer;
    }
  }
  return total;
}

function onceOnly(): string {
  const seen: string[] = [];
  do {
    seen.push("body");
  } while (false);
  while (false) {
    seen.push("skipped body");
  }
  while (true) {
    seen.push("left");
    break;
  }
  return seen.join(",");
}

// A literal inside a loop's body and inside its condition.
function literalsInLoops(xs: number[]): number {
  let sum = 0;
  for (let i = 0; true && i < xs.length; i++) {
    if (false) continue;
    if (true) {
      sum += xs[i];
    } else {
      sum -= 1000;
    }
  }
  return sum;
}

// An error is still an error when the branch around it goes.
function guarded(xs: string[], fail: boolean): string {
  try {
    if (!xs) return "no list";
    if (fail) throw new Error("asked to");
    return "ok";
  } catch (error) {
    return (error as Error).message;
  } finally {
    if (xs) log.push("finally");
  }
}

const log: string[] = [];

// A getter in a test runs, though the length of what it answers is never absent.
class Box {
  reads = 0;
  get items(): string[] {
    this.reads++;
    return [];
  }
}

function readsGetter(box: Box): number {
  if (box.items.length == null) return -1;
  if (box.items.length === undefined) return -2;
  return box.reads;
}

// So does a call.
function made(): string[] {
  log.push("made");
  return [];
}

function callsInTest(): string {
  if (!made()) return "falsy";
  return "truthy";
}

// Settled tests inside a short circuit, whose value is still read.
function inRange(n: number, start: number, end?: number): boolean {
  const typed =
    typeof n === "number" &&
    typeof start === "number" &&
    (typeof end === "undefined" || typeof end === "number");
  if (!typed) return false;
  if (typeof end === "undefined") return n >= 0 && n < start;
  return n >= start && n < end;
}

console.log(inRange(1, 2), inRange(5, 2), inRange(3, 2, 4), inRange(9, 2, 4));
console.log(twice((n) => n + 1)(1));
console.log(firstOf([]), firstOf([""]), firstOf(["a"]));
console.log(zeroOrMore(0), zeroOrMore(NaN), zeroOrMore(1));
console.log(lengthOrHole([1], 0), lengthOrHole([1], 5), lengthOrHole([NaN], 0), lengthOrHole([], 0));
console.log(maybeLength(), maybeLength([]), maybeLength(["a"]));
console.log(rowOf([[1]], 0), rowOf([[1]], 3));
console.log(nameAt(["a", ""], 0), nameAt(["a", ""], 1), nameAt(["a"], 9));
console.log(labelOf(null), labelOf("a"));
console.log(anyOf(null), anyOf(undefined), anyOf(0), anyOf([]));
console.log(absence(null), absence(undefined), absence([]));
console.log(eitherAbsence(null), eitherAbsence(undefined), eitherAbsence([]));
console.log(untilFound([4, 5, 6], 6), untilFound([], 1));
console.log(nestedLoops(10), onceOnly(), literalsInLoops([1, 2, 3]));
console.log(guarded(["a"], false), guarded(["a"], true));
console.log(readsGetter(new Box()));
console.log(callsInTest(), log.join(","));
