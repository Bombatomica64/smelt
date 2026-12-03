// Generic functions that loop `for...of` over a `Generator<T>`: an early
// `break` closes the generator (its `finally` runs), a `throw` out of the loop
// body closes it before the `catch`, and a generator that throws propagates
// through the loop. None of that inspects a `T`, so every function keeps it.
function firstK<T>(xs: Generator<T>, k: number): T[] {
  const out: T[] = [];
  for (const x of xs) {
    if (out.length >= k) break;
    out.push(x);
  }
  return out;
}

function collectUntilThrow<T>(xs: Generator<T>, stop: number): T[] {
  const out: T[] = [];
  try {
    for (const x of xs) {
      if (out.length === stop) throw new Error("stop at " + stop);
      out.push(x);
    }
  } catch (e) {
    console.log("caught", (e as Error).message);
  } finally {
    console.log("outer finally", out.length);
  }
  return out;
}

function lastOf<T>(xs: Generator<T>, fallback: T): T {
  let last = fallback;
  for (const x of xs) {
    last = x;
  }
  return last;
}

function* naturals(log: string[]): Generator<number> {
  let i = 0;
  try {
    while (true) {
      yield i++;
    }
  } finally {
    log.push("naturals closed at " + i);
  }
}

function* words(): Generator<string> {
  try {
    yield "a";
    yield "b";
    yield "c";
  } finally {
    console.log("words finally");
  }
}

function* failing(): Generator<number> {
  yield 1;
  yield 2;
  throw new Error("generator failed");
}

function* sevenEight(): Generator<number> {
  yield 7;
  yield 8;
}

const log: string[] = [];
console.log(firstK(naturals(log), 3).join(","));
console.log(log.join(";"));
console.log(firstK(words(), 2).join(","));
console.log(firstK(words(), 10).join(","));
console.log(collectUntilThrow(naturals(log), 2).join(","));
console.log(log.join(";"));
console.log(collectUntilThrow(words(), 1).join(","));
try {
  firstK(failing(), 5);
} catch (e) {
  console.log("propagated", (e as Error).message);
}
console.log(lastOf(words(), "none"));
console.log(lastOf(sevenEight(), -1));
