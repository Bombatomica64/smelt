// The signal is one object however it is reached.
const controller = new AbortController();
const signal: AbortSignal = controller.signal;
console.log(signal === controller.signal, controller.signal === controller.signal, signal instanceof AbortSignal, controller instanceof AbortController);
console.log(signal.aborted, signal.reason === undefined, typeof signal);
const seen: string[] = [];
const first = (): void => { seen.push("first " + signal.aborted + " " + (signal.reason as Error).name); };
const dropped = (): void => { seen.push("dropped"); };
signal.addEventListener("abort", first);
signal.addEventListener("abort", first);
signal.addEventListener("abort", dropped);
signal.addEventListener("abort", (event) => { seen.push("event " + event.type); }, { once: true });
signal.addEventListener("other", () => { seen.push("other"); });
signal.removeEventListener("abort", dropped);
signal.onabort = () => { seen.push("onabort"); };
controller.abort();
controller.abort("again");
console.log(seen.join("|"), signal.aborted, signal.reason.message, signal.reason instanceof DOMException, signal.reason instanceof Error);
signal.addEventListener("abort", () => { seen.push("late"); });
controller.abort();
console.log(seen.length);
// Reasons are handed on as they are.
for (const reason of ["text", 5, null, undefined, new TypeError("why")]) {
  const c = new AbortController();
  c.abort(reason);
  try { c.signal.throwIfAborted(); } catch (e) { console.log(e === reason, e instanceof Error ? e.name : e); }
}
new AbortController().signal.throwIfAborted();
// Statics.
const gone = AbortSignal.abort("gone");
console.log(gone.aborted, gone.reason, AbortSignal.abort().reason.name);
const both = AbortSignal.any([new AbortController().signal, controller.signal]);
console.log(both.aborted, both.reason === controller.signal.reason);
const source = new AbortController();
const any = AbortSignal.any([source.signal, new AbortController().signal]);
any.addEventListener("abort", () => console.log("any", any.reason));
console.log(any.aborted); source.abort("s"); console.log(any.aborted);
// In fields, options, lists, maps and untyped places.
interface Options { signal?: AbortSignal; ms: number }
function wait({ signal, ms }: Options): Promise<string> {
  return new Promise((resolve, reject) => {
    if (signal?.aborted) { reject(signal.reason); return; }
    const timer = setTimeout(() => { signal?.removeEventListener("abort", stop); resolve("done " + ms); }, ms);
    const stop = (): void => { clearTimeout(timer); reject(signal!.reason); };
    signal?.addEventListener("abort", stop, { once: true });
  });
}
class Job { private control = new AbortController(); get signal(): AbortSignal { return this.control.signal; } stop(why?: unknown): void { this.control.abort(why); } }
async function main(): Promise<void> {
  console.log(await wait({ ms: 1 }), await wait({ ms: 1, signal: new AbortController().signal }));
  const job = new Job();
  const running = wait({ ms: 1000, signal: job.signal });
  job.stop("stopped");
  try { await running; } catch (e) { console.log("caught", e); }
  try { await wait({ ms: 1, signal: job.signal }); } catch (e) { console.log("caught", e); }
  const bag: unknown[] = [job.signal];
  console.log(bag[0] === job.signal, bag.includes(job.signal), new Map([[job.signal, 1]]).get(job.signal));
  const loose: any = job;
  console.log(loose.signal.aborted, loose.signal.reason, (bag[0] as AbortSignal).aborted);
  const late = new AbortController(), view: any = late.signal;
  late.abort(1); console.log(view.aborted, view.reason);
  const back: any = new AbortController(); back.abort("untyped"); console.log((back as AbortController).signal.reason);
  const timed = AbortSignal.timeout(2);
  await wait({ ms: 20 }); console.log(timed.aborted, timed.reason.name);
  const maybe: AbortSignal | null = job.signal.aborted ? job.signal : null;
  console.log(maybe?.reason, maybe !== null && maybe.aborted);
  console.log(String(job.signal), Object.prototype.toString.call(new AbortController()), JSON.stringify(job.signal), Object.keys(job.signal).length);
}
main();
