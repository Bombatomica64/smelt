async function leaf(i: number): Promise<number> {
  await Promise.resolve();
  return i * 2;
}
async function none(i: number): Promise<void> {
  await leaf(i);
}
async function main(): Promise<void> {
  console.log(await Promise.all(Array.from({ length: 3 }, (_, i) => leaf(i))));
  console.log((await Promise.all(Array.from([4, 5], (x) => leaf(x)))).join());
  console.log((await Promise.all(Array.from(new Set([1, 2]), (x) => leaf(x)))).join());
  const pending = Array.from({ length: 2 }, async (_, i) => `n${await leaf(i)}`);
  for (const p of pending) console.log(await p);
  console.log((await Promise.all(Array.from({ length: 2 }, (_, i) => none(i)))).length);
  const nested = Array.from({ length: 2 }, (_, i) => [leaf(i), leaf(i + 1)]);
  for (const row of nested) console.log((await Promise.all(row)).join());
  const rows = Array.from({ length: 3 }, (_, id) => ({ id }));
  console.log(rows.map((r) => r.id).join());
  const settled = await Promise.allSettled(Array.from({ length: 2 }, (_, i) => leaf(i)));
  console.log(settled.map((s) => s.status).join());
  console.log(await Promise.race(Array.from({ length: 1 }, (_, i) => leaf(i + 7))));
}
// `race` and `any` over an array of promises answer one entry's value.
async function first(): Promise<void> {
  const fails = Array.from({ length: 3 }, async (_, i) => {
    await Promise.resolve();
    if (i < 2) throw new Error(`entry ${i}`);
    return `entry ${i}`;
  });
  console.log(await Promise.any(fails));
  try {
    console.log(await Promise.race(fails));
  } catch (error) {
    console.log("race:", (error as Error).message);
  }
  const none: Promise<string>[] = [];
  try {
    console.log(await Promise.any(none));
  } catch (error) {
    console.log((error as Error).name, (error as Error).message);
  }
}
// The elements are whatever the callback answers.
function elements(): void {
  const words = Array.from({ length: 3 }, (_, i) => "ab".repeat(i));
  const flags = Array.from({ length: 3 }, (_, i) => i % 2 === 0);
  const pairs = Array.from({ length: 2 }, (_, i): [number, string] => [i, `p${i}`]);
  const maybe = Array.from({ length: 3 }, (_, i) => (i === 1 ? undefined : i + 0.5));
  const adders = Array.from({ length: 2 }, (_, i) => (x: number) => x + i);
  const zeros = Array.from({ length: 2 }, () => 0);
  const maps = Array.from({ length: 2 }, () => new Map<string, number>());
  zeros[0] += 0.5;
  const [firstMap] = maps;
  firstMap.set("k", 1);
  console.log(words.join("|"), flags.join(), pairs.map(([n, s]) => `${n}${s}`).join());
  console.log(maybe.map((m) => m ?? -1).join(), adders.map((add) => add(10)).join());
  console.log(zeros.join(), maps.map((m) => m.size).join());
}
async function all(): Promise<void> {
  elements();
  await main();
  await first();
}
all();
