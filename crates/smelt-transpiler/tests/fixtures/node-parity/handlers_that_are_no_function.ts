// JavaScript ignores a handler that is no function: the value or the rejection
// passes through.
const show = (what: string) => (v: unknown) => console.log(what, v);
const bad = (what: string) => (e: any) => console.log(what, "rejected", e.message);
const boom = () => Promise.reject<number>(new Error("boom"));

// Untyped handlers.
const none: any = undefined, five: any = 5;
Promise.resolve(3).then(none).then(show("a"));
Promise.resolve(3).then(five, five).then(show("b"));
boom().then(none, none).then(show("c"), bad("c"));
boom().then((n) => n + 1, none).then(show("d"), bad("d"));
Promise.resolve(3).then(none, () => 9).then(show("e"), bad("e"));
boom().then(none, () => 9).then(show("f"), bad("f"));
boom().catch(none).then(show("g"), bad("g"));
boom().catch(five).catch(() => 7).then(show("h"), bad("h"));
Promise.resolve(4).finally(none).then(show("i"), bad("i"));
boom().finally(five).then(show("j"), bad("j"));

// Handlers that may be missing.
type On = ((n: number) => string) | undefined;
function run(on?: (n: number) => string, no?: (e: any) => string, fin?: () => void) {
  Promise.resolve(3).then(on).then(show("then"), bad("then"));
  Promise.resolve(3).then(on, no).then(show("both"), bad("both"));
  boom().then(on, no).then(show("both2"), bad("both2"));
  boom().catch(no).then(show("catch"), bad("catch"));
}
run(); run((n) => "n" + n, (e) => "e" + e.message, () => console.log("fin"));
Promise.resolve(1).then(null).then(show("null"));
Promise.resolve(1).then(undefined, undefined).then(show("undef"));
boom().then(null, (e) => "x").then(show("nullthen"));
boom().catch(null).then(show("n"), bad("nullcatch"));

// Callable objects, a list and a table of handlers, an untyped promise.
const co = Object.assign((n: number) => n + 100, { tag: "t" });
Promise.resolve(3).then(co).then(show("callable"));
Promise.resolve(3).then(co as any).then(show("callable any"));
const handlers: any[] = [undefined, (n: number) => n * 2, null, 5, async (n: number) => n + 1, "s", co];
let p: Promise<any> = Promise.resolve(1);
for (const h of handlers) p = p.then(h);
p.then(show("chain"));
const hs: (((n: number) => number) | undefined)[] = [undefined, (n) => n * 2];
let q = Promise.resolve(5);
for (const h of hs) q = q.then(h) as Promise<number>;
q.then(show("typed chain"));
const table: Record<string, any> = { a: 1, b: (e: any) => "caught " + e.message };
boom().catch(table.a).catch(table.zz).catch(table.b).then(show("table"));
async function f(on: any) { try { return await boom().then(on, on); } catch (e: any) { return "await " + e.message; } }
f(undefined).then(show("f")); f((e: any) => "h " + e.message).then(show("f2"));
const u: any = Promise.resolve(8);
u.then(undefined).then(show("untyped promise")); u.catch(5).finally(7).then(show("untyped finally"));

// Fields, `null` beside `undefined`, what a handler throws, and the order.
type Handler = ((n: number) => string) | null | undefined;
async function typed(on: Handler): Promise<string> { const got = await Promise.resolve(3).then(on); return "[" + got + "]"; }
async function same(on?: (n: number) => number): Promise<number> { const r: number = await Promise.resolve(3).then(on); return r + 1; }
async function rec(no?: ((e: any) => number) | null): Promise<number> { return boom().catch(no); }
class Listener { on?: (n: number) => Promise<number>; fail?: (e: Error) => number; done?: () => Promise<void>;
  run(): Promise<number> { return Promise.resolve(1).then(this.on, this.fail).finally(this.done); } }
setTimeout(async () => {
  console.log(await typed((n) => "n" + n), await typed(null), await typed(undefined));
  console.log(await same(), await same((n) => n * 10));
  console.log(await rec(() => 5)); try { await rec(null); } catch (e: any) { console.log("rec", e.message); }
  const l = new Listener(); console.log(await l.run());
  l.on = async (n) => { if (n) throw new Error("on"); return n; }; try { await l.run(); } catch (e: any) { console.log("run", e.message); }
  l.on = async (n) => n + 1; l.done = async () => { console.log("done"); }; console.log(await l.run());
  l.done = async () => { throw new Error("late"); }; try { await l.run(); } catch (e: any) { console.log(e.message); }
  const thrower: any = () => { throw new TypeError("t"); }, promised: any = () => Promise.reject(new Error("p"));
  for (const h of [thrower, promised]) {
    try { await Promise.resolve(1).then(h); } catch (e: any) { console.log("1", e.message); }
    try { await boom().catch(h); } catch (e: any) { console.log("2", e.message); }
    try { await Promise.resolve(1).finally(h); } catch (e: any) { console.log("3", e.message); }
  }
  const order: string[] = [];
  const none: any = undefined;
  const a = Promise.resolve().then(none).then(() => { order.push("a"); });
  const b = Promise.resolve().then(() => {}).then(() => { order.push("b"); });
  await Promise.all([a, b]); console.log(order);
}, 1);
