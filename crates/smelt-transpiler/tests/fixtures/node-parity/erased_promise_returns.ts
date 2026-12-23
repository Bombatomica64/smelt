// An erased promise returned where `Promise<T>` is declared is that promise: it is
// awaited, and its rejection is seen, however the function is written.
export {};
async function work(label: string): Promise<string> { await null; return label; }
const host: any = { work, bad: async () => { throw new Error("no"); }, n: 3 };
async function run(label: string, make: () => Promise<string>): Promise<void> {
  try { console.log(label, await make()); } catch (e) { console.log(label, String(e)); }
}
const held: any = work("held");
async function main(): Promise<void> {
  await run("value", () => held);
  await run("call", () => host.work("call"));
  await run("block", () => { return host.work("block"); });
  await run("async", async () => host.work("async"));
  await run("reject", () => host.bad());
  await run("named", function () { return held; });
  const kept: () => Promise<string> = () => held;
  await run("kept", kept);
  const nums: (() => Promise<number>)[] = [() => host.count()];
  host.count = async () => 4;
  console.log((await nums[0]()) + 1);
}
main();
async function declared(name: string): Promise<string> { return host[name](name); }
async function quiet(): Promise<void> { return host.later(); }
async function tail(): Promise<void> {
  host.later = async () => { await null; console.log("later ran"); };
  console.log(await declared("work"));
  try { await declared("bad"); } catch (e) { console.log("caught", String(e)); }
  await quiet();
  console.log("after later");
  const pick = async (flag: boolean): Promise<string> => { if (flag) return host.work("picked"); return "plain"; };
  console.log(await pick(true), await pick(false));
  const plain: () => Promise<any> = () => host.n;
  console.log(await plain());
}
setTimeout(() => { tail(); }, 5);
