const seen: string[] = [];
async function num(n: number): Promise<number> { seen.push("n" + n); return n; }
async function bad(): Promise<number> { throw new Error("no"); }
async function nothing(): Promise<void> { seen.push("void"); }
async function fwd(): Promise<void> { return nothing(); }
async function run(cb: () => Promise<void>): Promise<string> { try { await cb(); return "ok"; } catch { return "rejected"; } }
async function main(): Promise<void> {
  await fwd();
  const a = async (): Promise<void> => { return nothing(); };
  const b = async (f: boolean): Promise<void> => { if (f) { return; } return nothing(); };
  const c = async (f: boolean): Promise<number | string> => { if (f) { return num(1); } return "s"; };
  const d = async (f: boolean): Promise<number> => { try { if (f) { return bad(); } return num(2); } catch { return -1; } finally { seen.push("fin"); } };
  const e = async (xs: number[]): Promise<number> => { for (const x of xs) { if (x > 1) { return num(x); } } return 0; };
  await a(); await b(true); await b(false);
  console.log(await c(true), await c(false));
  console.log(await d(false), await d(true).catch(() => "outer"));
  console.log(await e([1, 5, 6]), await e([0]));
  console.log(await run(async () => { await num(9); }), await run(async () => { await bad(); }));
  console.log(await run(async () => nothing()));
  console.log(seen.join(","));
}
main();
