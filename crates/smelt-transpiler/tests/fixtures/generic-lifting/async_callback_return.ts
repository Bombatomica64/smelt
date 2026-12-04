// A type parameter whose only home is the promise an async callback returns.
// The callee keeps it generic (the callback is owned: it is held across an
// `await`), and each caller's `async` arrow, which TypeScript types from its
// own body, binds it: `mapAsync(words, async (w) => w.length)` is a
// `number[]` the caller reads as numbers, not erased values.
async function mapAsync<T, R>(xs: readonly T[], f: (x: T, i: number) => Promise<R>): Promise<R[]> {
  const out: R[] = [];
  for (let i = 0; i < xs.length; i++) {
    out.push(await f(xs[i], i));
  }
  return out;
}

async function retry<T>(run: () => Promise<T>, attempts: number): Promise<T> {
  let failure: unknown = undefined;
  for (let i = 0; i < attempts; i++) {
    try {
      return await run();
    } catch (error) {
      failure = error;
    }
  }
  throw failure;
}

async function foldAsync<T, U>(xs: readonly T[], step: (acc: U, x: T) => Promise<U>, seed: U): Promise<U> {
  let acc = seed;
  for (const x of xs) {
    acc = await step(acc, x);
  }
  return acc;
}

// An async arrow whose contextual return names the ENCLOSING function's own
// type parameter (`Promise<T>` of `settleAll`) is not judged by its awaited
// type alone: that `T` is in scope, so the arrow keeps it.
async function settleAll<T>(xs: readonly T[]): Promise<T[]> {
  return mapAsync(xs, async (x) => x);
}

// The owned callback crosses an erased seam (`wrapLimited` takes and returns
// `any`), which converts it through the erased carrier whatever the body does
// with an `R`. That is no inspection of `R`, so both parameters still lift.
let wraps = 0;
function wrapLimited(fn: any, limit: number): any {
  wraps += limit;
  return fn;
}

async function mapLimited<T, R>(xs: readonly T[], f: (x: T, i: number) => Promise<R>, limit?: number): Promise<R[]> {
  if (limit != null) {
    f = wrapLimited(f, limit);
  }
  const out: R[] = [];
  for (let i = 0; i < xs.length; i++) {
    out.push(await f(xs[i], i));
  }
  return out;
}

async function main(): Promise<void> {
  const words = ["a", "bb", "ccc"];
  const lengths = await mapAsync(words, async (w) => w.length);
  console.log(lengths[0] + lengths[1] + lengths[2]);
  const tagged = await mapAsync(words, async (w, i) => w + i);
  console.log(tagged.join(","));
  const doubled = await mapAsync([1, 2], (n) => Promise.resolve(n * 2));
  console.log(doubled[1]);
  let calls = 0;
  const value = await retry(async () => {
    calls += 1;
    if (calls < 3) {
      throw new Error("not yet");
    }
    return "ok";
  }, 5);
  console.log(value.toUpperCase(), calls);
  const total = await foldAsync(words, async (acc, w) => acc + w.length, 10);
  console.log(total + 1);
  const same = await settleAll([true, false]);
  console.log(same[0] && !same[1]);
  const sizes = await mapLimited(["a", "bb"], async (w) => w.length, 2);
  console.log(sizes[0] + sizes[1], wraps);
  const labels = await mapLimited([1, 2], async (n, i) => `${n}:${i}`);
  console.log(labels.join(" "));
}

main();
