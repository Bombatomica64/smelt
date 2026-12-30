// `yield*` and `for await` over untyped values in asynchronous generators, and a
// generator held as `any` that is returned a value.
async function* ticks(): AsyncGenerator<number, string, any> { try { const s = yield 1; console.log("s", s); yield 2; } finally { console.log("fin"); } return "end"; }
function* plain(): Generator<number, string> { yield 5; yield 6; return "p"; }
async function* outer(v: any): AsyncGenerator<any, any, any> { const r = yield* v; console.log("r", r); return r; }
async function main(): Promise<void> {
  const a = outer(ticks()); console.log((await a.next()).value, (await a.next("in")).value, (await a.next()).value);
  const b = outer(ticks()); await b.next(); const done = await b.return("bye"); console.log(done.done, done.value);
  for await (const x of outer(plain())) console.log("p", x);
  for await (const x of outer([Promise.resolve(1), 2])) console.log("l", x);
  const v: any = ticks();
  for await (const x of v) { console.log("w", x); break; }
  const g: any = plain();
  for await (const x of g) { console.log("g", x); break; }
  const ps: any = [Promise.resolve(3), 4];
  for await (const x of ps) console.log("ps", x);
  try { for await (const x of outer(null)) console.log(x); } catch (e) { console.log(e instanceof TypeError); }
}
async function held(): Promise<void> {
  const t = ticks(); await t.next(); const r = await t.return("x"); console.log(r.done, r.value);
  const v: any = ticks(); await v.next(); const s = await v.return("y"); console.log(s.done, s.value);
  for await (const x of ticks()) { console.log("w", x); break; }
}
function* echo(): Generator<any, any, any> { const r: any = yield 1; return r; }
const a = echo(); a.next(); console.log("sent", a.next("x").value);
main().then(held).then(() => console.log("done"));
