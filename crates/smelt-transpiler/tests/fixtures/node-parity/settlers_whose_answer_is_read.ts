export {};
function log(f: () => void): unknown { return f(); }
console.log(log(() => 3 as unknown as void));
const processor = async (res: (value: number[]) => void) => {
  const results: number[] = [];
  for (let i = 0; i < 3; i++) results.push(await Promise.resolve(i));
  return res(results);
};
const queues = [1, 2].map(() => new Promise<number[]>(processor));
console.log(await Promise.all(queues));
function both(ok: (value: string) => void, no: (reason: Error) => void): void {
  const answer: unknown = ok("first"); console.log(answer, no(new Error("late")) as unknown);
}
console.log(await new Promise<string>(both));
const failing = (_: (value: string) => void, no: (reason?: any) => void): void => { console.log(no(new TypeError("no")) as unknown); };
try { await new Promise<string>(failing); } catch (e) { console.log((e as Error).name, (e as Error).message); }
