// An async function that returns a value on one arm and a promise on the other.
export {};
const later = async (n: number, name: string): Promise<number> => {
  console.log("start", name);
  return n;
};
const fails = async (): Promise<number> => {
  throw new Error("late");
};

async function cond(c: boolean): Promise<number | string> {
  return c ? "now" : later(1, "cond");
}
async function nested(k: number): Promise<number> {
  return k === 0 ? 0 : k === 1 ? later(1, "nested") : later(2, "deep");
}
async function guard(c: boolean): Promise<number | false> {
  return c && later(3, "guard");
}
async function awaited(c: boolean): Promise<string> {
  const v = await (c && later(4, "awaited"));
  return `${v}`;
}
async function awaitedCond(c: boolean): Promise<number> {
  const v = await (c ? later(5, "c") : 6);
  return v + 1;
}
async function coalesced(p?: Promise<number>): Promise<number> {
  return p ?? 7;
}
async function passed(p?: Promise<number>): Promise<number | undefined> {
  return p;
}
async function nothing(p?: Promise<void>): Promise<void> {
  return p;
}
async function caught(c: boolean): Promise<number> {
  try {
    return c ? 1 : await fails();
  } catch (e) {
    return -1;
  }
}
const arrow = async (c: boolean): Promise<number> => (c ? later(8, "arrow") : 9);
const list = async (xs: number[]): Promise<number[]> =>
  Promise.all(xs.map(async (x) => (x > 1 ? later(x * 10, "list") : x)));
function held(c: boolean): number | Promise<number> {
  return c ? 1 : later(2, "held");
}

async function main(): Promise<void> {
  console.log(await cond(true), await cond(false));
  console.log(await nested(0), await nested(1), await nested(2));
  console.log(await guard(true), await guard(false));
  console.log(await awaited(true), await awaited(false));
  console.log(await awaitedCond(true), await awaitedCond(false));
  console.log(await coalesced(), await coalesced(later(10, "p")));
  console.log(await passed(), await passed(later(11, "q")));
  await nothing();
  await nothing(Promise.resolve());
  console.log(await caught(true), await caught(false));
  console.log(await arrow(true), await arrow(false), (await list([1, 2])).join());
  console.log(await held(true), await held(false));
  for await (const s of new Set([Promise.resolve("x"), Promise.resolve("y")])) console.log(s);
  const p1 = later(1, "k");
  const jobs = new Set([p1, p1, later(2, "l")]);
  console.log(jobs.size, jobs.has(p1), jobs.delete(p1), jobs.has(p1));
  const maybe = new Set<Promise<number> | number>([p1, 3, p1]);
  console.log(maybe.size, maybe.has(p1), maybe.has(3));
  let last = 0;
  for await (last of [later(1, "a"), 2]) console.log("item", last);
  for await (const { id } of [Promise.resolve({ id: 5 }), { id: 6 }]) console.log(id);
  try {
    for await (const n of [Promise.resolve(1), fails()]) console.log(n);
  } catch (e) {
    console.log((e as Error).message);
  }
}
main();
