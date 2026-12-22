// `return p` in an `async` function settles with what `p` settles with, on the
// ways that return one, after `finally` and outside the enclosing `catch`.
async function reject(): Promise<number> { throw new Error("no"); }
async function plain(p: Promise<number>): Promise<number> { try { return p; } catch (e) { return -1; } }
async function maybe(p?: Promise<number>): Promise<number | undefined> { try { return p; } catch (e) { return -1; } finally { console.log("finally"); } }
async function awaited(p?: Promise<number>): Promise<number | undefined> { try { return await p; } catch (e) { return -1; } }
async function show(name: string, p: Promise<number | undefined>): Promise<void> { try { console.log(name, await p); } catch (e) { console.log(name, "rejected"); } }
async function guarded(): Promise<void> {
  const inner = async (p?: Promise<number>): Promise<number | undefined> => { try { return p; } catch (e) { return -2; } };
  await show("plain", plain(reject())); await show("maybe", maybe(reject())); await show("absent", maybe());
  await show("awaited", awaited(reject())); await show("inner", inner(reject())); await show("inner absent", inner());
}
async function slow(n: number): Promise<number> { return n; }
type Handler = (n: number) => Promise<number | null>;
interface Box { load(n: number): Promise<number | null>; }
async function mixed(): Promise<void> {
  const f = async (n: number): Promise<number | null> => { if (n > 1) { return slow(n); } return null; };
  const g = async (n: number): Promise<number> => { if (n > 1) { return slow(n); } return 0; };
  const h: Handler = async (n) => { if (n > 1) { return slow(n); } return null; };
  const k: Handler = async function (n) { try { if (n > 1) { return slow(n); } } finally { console.log("finally", n); } return null; };
  const box: Box = { async load(n) { if (n > 1) { return slow(n); } return null; } };
  const same: Handler = async (n) => slow(n);
  const p = slow(9); const forward = async () => p; console.log(forward() === p);
  console.log(await f(1), await f(2), await g(1), await g(2), await h(1), await h(2), await k(1), await k(2), await box.load(1), await box.load(2), await same(3));
}
async function declared(n: number) { if (n > 1) { return slow(n); } return null; }
const arrow = async (n: number) => { if (n > 1) { return slow(n); } return null; };
class Loader { async load(n: number) { if (n > 1) { return slow(n); } return null; } }
async function run(): Promise<void> {
  await guarded();
  await mixed();
  const loader = new Loader();
  const literal = { async load(n: number) { if (n > 1) { return slow(n); } return null; } };
  console.log(await declared(1), await declared(2), await arrow(1), await arrow(2));
  console.log(await loader.load(1), await loader.load(2), await literal.load(1), await literal.load(2));
}
void run();
