// A sync-or-async function (`Promise<T> | T`, either arm order), common in
// hono and es-toolkit: typed and erased (`any`, `unknown`) callers, awaited
// and inspected without awaiting. Each must print what Node prints.

function maybeAsync<T>(value: T, delay: boolean): Promise<T> | T {
  if (delay) return Promise.resolve(value);
  return value;
}
function valueFirst<T>(value: T, delay: boolean): T | Promise<T> {
  return delay ? Promise.resolve(value) : value;
}
async function main() {
  const a = await maybeAsync(3, true);
  const b = await maybeAsync("s", false);
  console.log(a, b);
  const c = maybeAsync(4, false);
  if (c instanceof Promise) { console.log("promise"); } else { console.log("value", c + 1); }
  const d = valueFirst(5, true);
  console.log(d instanceof Promise, await d);
  const e = valueFirst({ n: 6 }, false);
  console.log(e instanceof Promise ? "promise" : e.n);
  const raw: any = JSON.parse('{"k":[1,2]}');
  const f = await maybeAsync(raw, true);
  console.log(JSON.stringify(f));
  const g = valueFirst(raw, false);
  console.log(g instanceof Promise, JSON.stringify(g));
  const h: unknown = JSON.parse("7");
  console.log(await valueFirst(h, true), await maybeAsync(h, false));
}
main();
