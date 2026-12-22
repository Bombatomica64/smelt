// `p.catch(h)` and `p.then(f, h)` settle with either continuation's value,
// typed as the union of the two when they differ.
async function ok(n: number): Promise<number> { return n; }
async function bad(n: number): Promise<number> { throw new Error("x".repeat(n)); }
async function main(): Promise<void> {
  const failed = await Promise.all([ok(1), bad(5), ok(6)]).catch((e: Error) => [-1, e.message.length]);
  console.log(String(failed), failed.length);
  const passed = await Promise.all([ok(1), ok(2), ok(6)]).catch((e: Error) => [-1, e.message.length]);
  console.log(String(passed), passed.length);
  const word = await bad(2).catch((e: Error) => "caught " + e.message);
  const num = await ok(7).catch((e: Error) => "caught " + e.message);
  console.log(word, typeof word, num, typeof num);
  const same = await bad(3).catch(() => 0);
  console.log(same + 1);
  const viaThen = await bad(4).then((n) => n * 2, (e: Error) => e.message);
  const viaThenOk = await ok(4).then((n) => n * 2, (e: Error) => e.message);
  console.log(viaThen, viaThenOk);
  const flattened = await bad(1).catch(async () => [9, 9]);
  console.log(String(flattened));
}
main();
