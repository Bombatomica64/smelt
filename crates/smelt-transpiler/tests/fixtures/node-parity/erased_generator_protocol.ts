// `next(value)`, `return` and `throw` of a generator reached through `any`.
const log: string[] = [];
function* g(): Generator<number, string, number> {
  try {
    const a = yield 1;
    log.push("got " + a);
    yield a * 2;
    return "end";
  } finally {
    log.push("closed");
  }
}
const it: any = g();
console.log(
  JSON.stringify(it.next()),
  JSON.stringify(it.next(21)),
  JSON.stringify(it.return("bye")),
  JSON.stringify(it.next()),
  log.join(),
);
const over: any = (function* (): Generator<number, number> {
  try {
    yield 1;
  } finally {
    return 5;
  }
})();
over.next();
console.log(JSON.stringify(over.return(7)));
const th: any = (function* (): Generator<string, number> {
  try {
    yield "a";
  } catch (e) {
    yield "caught " + (e as Error).message;
  }
  return 3;
})();
th.next();
console.log(JSON.stringify(th.throw(new Error("x"))), JSON.stringify(th.next()));
const fresh: any = g();
console.log(JSON.stringify(fresh.return("early")), JSON.stringify(fresh.next()));
const vals: any = new Set([1, 2, 3]).values();
const [v1] = vals;
const [v2] = vals;
console.log(v1, v2, typeof vals.return, typeof it.return, typeof it.throw, Object.keys(it).length);
const gen: any = g();
const [z] = gen;
console.log(z, gen.next().done, log.length);
