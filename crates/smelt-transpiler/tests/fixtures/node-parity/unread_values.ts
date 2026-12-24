// Values nothing reads. Each group pairs one whose computing does nothing else
// with one whose computing prints, throws, or is read out of sequence.

const log: string[] = [];

class Counter {
  count = 0;
  items: string[] = ["stored"];
  get next(): number {
    this.count++;
    log.push("getter");
    return this.count;
  }
}

// A stored field only loads; a getter runs.
function readsFields(c: Counter): number {
  const stored = c.items;
  const computed = c.next;
  return c.count;
}

// A getter of an object literal, behind an interface and behind `any`.
interface Named {
  name: string;
}

function readsNamed(value: Named): string {
  const name = value.name;
  return "read";
}

function readsAny(value: any): string {
  const name = value.name;
  return "read any";
}

// A subclass answers a field of its interface with a getter.
interface Sized {
  size: number;
}

class Loud {
  get size(): number {
    log.push("size");
    return 1;
  }
}

function readsSized(value: Sized): string {
  const size = value.size;
  return "sized";
}

// `==` converts an object with its `valueOf`; `===` does not.
class Money {
  cents: number;
  constructor(cents: number) {
    this.cents = cents;
  }
  valueOf(): number {
    return this.cents;
  }
}

function compares(a: any, b: any): string {
  const strict = a === b;
  const loose = a == b;
  return "compared";
}

// Reading a property of `undefined` throws, though nothing reads the answer.
function readsMissing(counters: Counter[], wanted: number): string {
  try {
    const items = counters.find((c) => c.count === wanted)!.items;
    return "no error";
  } catch (error) {
    return "threw";
  }
}

// A handler reads what the `try` had written when the call threw.
function progress(a: string, b: string, c: string, step: () => void): string {
  let state = a;
  try {
    state = b;
    step();
    state = c;
  } catch {
    return `caught at ${state}`;
  }
  return `done at ${state}`;
}

function progressFinally(a: string, b: string, c: string, step: () => void): string {
  let state = a;
  try {
    try {
      state = b;
      step();
      state = c;
    } finally {
      log.push(`finally at ${state}`);
    }
  } catch {}
  return state;
}

function fails(): void {
  throw new Error("step");
}

// A closure reads its capture when it runs.
function captured(a: string, b: string): string {
  let current = a;
  const read = () => current;
  current = b;
  return read();
}

// A loop reads what the turn before wrote; the last write is never read.
function untilRepeat(xs: string[]): string {
  let last = "";
  for (const x of xs) {
    if (x === last) return `repeats ${x}`;
    last = x;
  }
  return "no repeat";
}

// The first value is never read; the branches write the binding it declares.
function overwritten(a: string, b: string, c: string, pick: boolean): string {
  let state = a;
  if (pick) {
    state = b;
  } else {
    state = c;
  }
  let rewritten = a;
  rewritten = b;
  return state;
}

// A generator's `finally` reads what was written before the `yield`.
function* steps(a: string, b: string): Generator<string> {
  let state = a;
  try {
    state = b;
    yield "one";
    state = a;
  } finally {
    log.push(`left at ${state}`);
  }
}

// So does code after an `await`.
async function later(a: string, b: string): Promise<string> {
  let state = a;
  const before = state;
  state = b;
  await Promise.resolve();
  return state;
}

// Copies: none is read, and the original is still whole.
function copies(xs: string[]): number {
  const alias = xs;
  const second = alias;
  const length = xs.length;
  const again = length;
  const ignored = [xs, second];
  xs.push("more");
  return xs.length;
}

console.log(readsFields(new Counter()));
console.log(readsNamed({ get name() { log.push("literal getter"); return "n"; } }));
console.log(readsAny({ get name() { log.push("any getter"); return "n"; } }));
console.log(readsSized(new Loud()));
console.log(compares(new Money(5), 5));
console.log(readsMissing([new Counter()], 7), readsMissing([new Counter()], 0));
console.log(progress("a", "b", "c", fails), progress("a", "b", "c", () => {}));
console.log(progressFinally("a", "b", "c", fails), progressFinally("a", "b", "c", () => {}));
console.log(captured("a", "b"));
console.log(overwritten("a", "b", "c", true), overwritten("a", "b", "c", false));
console.log(untilRepeat(["a", "b", "b"]), untilRepeat(["a", "b"]));
for (const step of steps("a", "b")) {
  console.log(step);
  break;
}
console.log(copies(["a"]));
later("a", "b").then((state) => {
  console.log(state);
  console.log(log.join("\n"));
});
