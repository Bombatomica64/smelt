// The turns an async generator takes, counted by a chain of promise jobs, and
// the order in which it answers requests made while it runs.
let clock = 0;
const log: string[] = [];
function tick(n: number): void {
  if (n > 0) Promise.resolve().then(() => { clock += 1; tick(n - 1); });
}
const at = (name: string): void => { log.push(`${name}@${clock}`); };
async function* two(x = 1): AsyncGenerator<number, string, unknown> {
  at("start");
  yield x;
  at("again");
  yield x + 1;
  at("end");
  return "r";
}
async function* falls() { yield 1; }
async function* promises() { yield Promise.resolve(7); }
tick(60);
at("sync");
(async () => { for await (const v of two()) at(`v${v}`); at("done"); })();
const it = two(5);
at("made");
const steps = [it.next(), it.next(), it.next()];
at("asked");
steps.forEach((s, i) => s.then((r) => at(`s${i}:${r.value}:${r.done}`)));
(async () => { for await (const v of falls()) at(`f${v}`); at("fell"); })();
(async () => { for await (const v of promises()) at(`p${v}`); at("pdone"); })();
async function* fails() { yield 1; throw new Error("no"); }
const bad = fails();
bad.next().then((r) => at(`b${r.value}`));
bad.next().then(() => at("never"), (e) => at((e as Error).message));
bad.next().then((r) => at(`after${r.done}`));
const shut = two(3); shut.return("early").then((r) => at(`shut${r.value}:${r.done}`));
shut.next().then((r) => at(`shut2${r.done}`));
const raised = two(4); raised.throw(new Error("in")).catch((e) => at((e as Error).message));
async function plain(): Promise<void> { await 5; at("await5"); await null; at("awaitnull"); }
plain();
setTimeout(() => { for (const l of log) console.log(l); }, 5);
const half = two(8);
half.next().then((r) => at(`half${r.value}`));
half.return("cut").then((r) => at(`cut${r.value}:${r.done}`));
