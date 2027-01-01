// A reason thrown inside an async function rejects it, optional calls and default values.
async function step(signal?: AbortSignal): Promise<string> { signal?.throwIfAborted(); await Promise.resolve(); signal?.throwIfAborted(); return "ran"; }
function watch(signal: AbortSignal = new AbortController().signal, log: string[] = []): string[] { signal.addEventListener("abort", function () { log.push("w"); }); return log; }
// An object the program asserts to be a signal answers with its own properties.
const calls: string[] = [];
const fake = { aborted: true, reason: "fake", addEventListener(kind: string, f: () => void) { calls.push(kind); f(); }, removeEventListener(kind: string) { calls.push("-" + kind); }, throwIfAborted() { throw "fake thrown"; } } as unknown as AbortSignal;
fake.addEventListener("abort", () => { calls.push("called"); });
fake.removeEventListener("abort", () => {});
try { fake.throwIfAborted(); } catch (e) { calls.push(String(e)); }
console.log(fake.aborted, fake.reason, calls.join());
// A class of the program with a method of that name.
class Plane { aborted = 0; abort(): number { this.aborted += 1; return this.aborted; } addEventListener(kind: string): string { return "plane " + kind; } }
const plane = new Plane(); plane.abort(); console.log(plane.abort(), plane.aborted, plane.addEventListener("x"));
// Generic and untyped code.
function same<T>(value: T): T { return value; }
function poke(value: any): void { value.abort("poked"); value.abort("twice"); }
const c = same(new AbortController()); poke(c); console.log(c.signal.reason, same(c.signal).aborted, same(c) === c);
const un: any = new AbortController().signal; console.log(un instanceof AbortSignal, un.aborted);
// A listener that removes another, and one that is added while they run.
const d = new AbortController(), order: string[] = [];
const second = (): void => { order.push("second"); };
d.signal.addEventListener("abort", () => { order.push("one"); d.signal.addEventListener("abort", () => order.push("added")); });
d.signal.addEventListener("abort", second);
d.signal.onabort = () => { order.push("replaced"); }; d.signal.onabort = (event) => { order.push("on " + (event.target === d.signal)); };
d.signal.addEventListener("abort", () => { order.push("last"); });
d.abort(); console.log(order.join());
const off = new AbortController(); off.signal.onabort = () => console.log("never"); off.signal.onabort = null; off.abort();
// An event of that name tells the listeners and aborts nothing.
const told = new AbortController(); let heard = 0;
told.signal.addEventListener("abort", () => { heard += 1; });
const events: Event[] = []; const teller = new AbortController();
teller.signal.addEventListener("abort", (event) => { events.push(event); }); teller.abort();
told.signal.dispatchEvent(events[0]); console.log(heard, told.signal.aborted);
told.abort(); console.log(heard, told.signal.aborted);
// Requests follow their signal.
const source = new AbortController();
const request = new Request("http://a.test/", { signal: source.signal });
console.log(request.signal === source.signal, request.signal === request.signal, request.signal.aborted);
source.abort("req"); console.log(request.signal.aborted, request.signal.reason);
// A union, a set, a comparison with null, truth.
const mixed: (AbortSignal | string | number)[] = [c.signal, "s", 3];
console.log(mixed.map((x) => x instanceof AbortSignal ? "signal " + x.aborted : typeof x).join());
console.log(new Set([c.signal, c.signal, source.signal]).size, c.signal ? "yes" : "no", { s: c.signal }.s.aborted, "reason" in c.signal);
async function main(): Promise<void> {
  console.log(await step(), await step(new AbortController().signal));
  const late = new AbortController(); const running = step(late.signal); late.abort(new Error("late"));
  try { await running; } catch (e) { console.log((e as Error).message); }
  try { await step(AbortSignal.abort()); } catch (e) { console.log((e as Error).name, e instanceof DOMException); }
  const w = new AbortController(), log = watch(w.signal); w.abort(); console.log(log.length, watch().length);
}
main();
