export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
async function load<T>(k: string): Promise<T> { return src[k] as T; }
async function run(): Promise<void> {
  const s = await load<string>("missing"); console.log(s, typeof s, [s]);
  const n = await load<number>("b"); console.log(n, typeof n);
  console.log([await load<string>("missing")], (await load<string>("b")).length);
  load<number>("b").then((n) => { console.log(n, typeof n); });
}
run();
