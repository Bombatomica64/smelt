// A function declared in a block belongs to that block: sibling blocks and the enclosing scope may use its name for others.
export {};
{
  function twin(a: number): number {
    return a + 1;
  }
  console.log(twin(1));
}
{
  function twin(a: string): string {
    return a + "!";
  }
  console.log(twin("x"));
}
{
  function* twin(): Generator<number, string, number> {
    const x = yield 1;
    return "r" + x;
  }
  const i = twin();
  i.next();
  console.log(i.next(3));
}
{
  async function* twin(): AsyncGenerator<string, number, void> {
    yield "s";
    return 2;
  }
  twin()
    .next()
    .then((r) => {
      console.log(r);
      return generators();
    });
}

function shadowed(): string {
  function pick(): string {
    return "outer";
  }
  const seen = [pick()];
  {
    function pick(): number {
      return 1;
    }
    seen.push(String(pick() + 1));
  }
  for (const [k, v] of [["k", 2]] as [string, number][]) {
    seen.push(own(k));
    function own(key: string): string {
      return key + v;
    }
  }
  while (seen.length < 5) {
    function pick(n: number): string {
      return n > 1 ? "w" + pick(n - 1) : "w";
    }
    seen.push(pick(seen.length));
  }
  if (seen.length > 0) {
    function own(n: number): number {
      return n * 2;
    }
    seen.push(String(own(4)));
  }
  seen.push(pick());
  return seen.join();
}
console.log(shadowed());

function top(): string {
  return "module";
}
const label = "module label";
{
  function top(n: number): number {
    return n;
  }
  const label = top(7);
  console.log(label);
}
console.log(top(), label);

function recursion(): string {
  const kept: ((n: number) => string)[] = [];
  const out: boolean[] = [];
  for (let i = 0; i < 3; i++) {
    function own(n: number): string {
      return n > 0 ? i + own(n - 1) : ".";
    }
    kept.push(own);
  }
  for (const n of [3, 4]) {
    out.push(even(n));
    function even(k: number): boolean {
      return k === 0 || odd(k - 1);
    }
    function odd(k: number): boolean {
      return k !== 0 && even(k - 1);
    }
  }
  if (out.length > 1) {
    function even(k: number): string {
      return k === 0 ? "even" : odd(k - 1);
    }
    function odd(k: number): string {
      return k === 0 ? "odd" : even(k - 1);
    }
    return kept.map((f) => f(2)).join() + out.join() + odd(5);
  }
  return "";
}
console.log(recursion());

// A generator declared in a function body, sync and async, with what it runs on the way out.
async function generators(): Promise<void> {
  const log: string[] = [];
  async function* plain(n: number): AsyncGenerator<number, void, unknown> {
    try {
      for (let i = 0; i < n; i++) {
        if (i === 3) {
          return;
        }
        yield i;
      }
    } finally {
      log.push("closed");
    }
  }
  async function* waits(n: number): AsyncGenerator<string, number, string> {
    const got = yield await Promise.resolve("a" + n);
    if (got === "x") {
      throw new Error("boom");
    }
    return got.length;
  }
  for await (const v of plain(9)) {
    log.push(String(v));
  }
  for await (const v of plain(9)) {
    log.push(String(v));
    if (v === 1) {
      break;
    }
  }
  const w = waits(1);
  console.log(await w.next(), await w.next("four"));
  const e = waits(2);
  await e.next();
  try {
    await e.next("x");
  } catch (error) {
    console.log((error as Error).message);
  }
  console.log(log.join());
}
