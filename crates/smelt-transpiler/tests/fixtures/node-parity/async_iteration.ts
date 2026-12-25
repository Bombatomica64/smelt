// for await over async generators, a class with an async iterator and lists of promises.
export {};
async function* gen(n: number): AsyncGenerator<number, string> {
  try {
    for (let i = 0; i < n; i++) {
      await null;
      yield i;
    }
  } finally {
    console.log("closed");
  }
  return "end";
}
async function first(): Promise<number> {
  for await (const x of gen(5)) {
    if (x === 2) return x;
  }
  return -1;
}
async function all(): Promise<void> {
  console.log(await first());
  let last = 0;
  for await (last of gen(3)) {
    if (last === 1) continue;
    console.log("at", last);
  }
  console.log(last);
  try {
    for await (const y of gen(2)) {
      throw new Error("stop" + y);
    }
  } catch (e) {
    console.log((e as Error).message);
  }
  outer: for await (const a of gen(2)) {
    for await (const b of gen(2)) {
      if (b === 1) continue outer;
      console.log(a, b);
    }
  }
}
class Feed {
  constructor(private items: string[]) {}
  async *[Symbol.asyncIterator](): AsyncGenerator<string> {
    for (const s of this.items) yield s;
  }
}
async function feed(): Promise<void> {
  for await (const s of new Feed(["f", "g"])) console.log(s);
}
all().then(feed);
