// `await` of a promise that may be absent: the promise is awaited where there is
// one, and both ways suspend for one job turn.
interface Hooks { later?: (n: number) => Promise<number>; pending?: Promise<string>; }
async function viaCall(h: Hooks): Promise<string> { const v = await h.later?.(4); return `${v}`; }
async function viaField(h: Hooks): Promise<number> { const s = await h.pending; return s === undefined ? -1 : s.length; }
async function viaParam(p: Promise<number> | undefined): Promise<string> { const v = await p; return `${v}`; }
async function viaNull(p: Promise<number> | null): Promise<boolean> { const v = await p; return v === null; }
async function viaBoth(p?: Promise<number> | null): Promise<string> { const v = await p; return `${v === null}:${v === undefined}:${v ?? "none"}`; }
async function sum(p: Promise<number> | undefined, q: Promise<number> | undefined): Promise<number> { return ((await p) ?? 10) + ((await q) ?? 20); }
async function nothing(p?: Promise<void>): Promise<string> { await p; return "done"; }
async function fails(p?: Promise<number>): Promise<string> { try { return `${await p}`; } catch (e) { return (e as Error).message; } }
async function asReturn(p?: Promise<number>): Promise<number | undefined> { return p; }
const arrow = async (p?: Promise<number>): Promise<number | undefined> => p;
const inferred = async (p: Promise<number> | null) => p;
async function chosen(on: boolean): Promise<number | null> { return on ? slow(7) : null; }
async function reject(): Promise<number> { throw new Error("no"); }
async function slow(n: number): Promise<number> { await Promise.resolve(); return n; }
const order: string[] = [];
async function step(name: string, p?: Promise<number>): Promise<void> { order.push(name + "1"); await p; order.push(name + "2"); }
async function run(): Promise<void> {
  console.log(await viaCall({}), await viaCall({ later: async (n) => n * 2 }));
  console.log(await viaField({}), await viaField({ pending: Promise.resolve("abc") }));
  console.log(await viaParam(undefined), await viaParam(slow(3)));
  console.log(await viaNull(null), await viaNull(slow(3)));
  console.log(await viaBoth(null), await viaBoth(), await viaBoth(slow(0)));
  console.log(await sum(undefined, slow(1)), await sum(slow(2), undefined), await sum(slow(1), slow(2)));
  console.log(await nothing(), await nothing(Promise.resolve()));
  console.log(await fails(), await fails(slow(1)), await fails(reject()));
  console.log(await asReturn(), await asReturn(slow(5)));
  console.log(await arrow(), await arrow(slow(6)), await inferred(null), await inferred(slow(8)));
  console.log(await chosen(true), await chosen(false));
  console.log((await Promise.all([1, 2].map(async (n) => (n > 1 ? slow(n) : undefined)))).join("|"));
  console.log((await Promise.all([1, 2].map(async (n) => { if (n > 1) { return slow(n); } return null; }))).join("|"));
  const a = step("a"); const b = step("b", Promise.resolve(1)); const c = step("c");
  order.push("sync"); await a; await b; await c;
  console.log(order.join());
}
void run();
