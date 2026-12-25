// A generic function kept erased answers a record with a function at its own parameters.
type Held<I> = { readonly call: (x: I) => void; readonly flush: () => void; readonly isIdle: boolean };
function make<I>(run: (xs: readonly I[]) => void): Held<I> { const held: I[] = []; return { call: (x: I) => { held.push(x); }, flush: () => { run(held); }, isIdle: true }; }
type Req<P extends any[], R> = { readonly params: P; readonly done: (r: R) => void };
function batch<P extends any[], B, R>(callback: (rs: readonly P[]) => Promise<B>, extractor: (b: B, i: number, ...p: P) => R) {
  const inner = make((rs: readonly Req<P, R>[]) => {
    void callback(rs.map(({ params }) => params)).then((b) => { for (const [i, { params, done }] of rs.entries()) { done(extractor(b, i, ...params)); } });
  });
  return { ...inner, call: async (...params: P) => new Promise<R>((resolve) => { inner.call({ params, done: resolve }); }) };
}
const a = batch(async (rs: readonly [number][]) => rs.map(([n]) => n * 2), (b, i) => b[i]);
const p = a.call(4); a.flush(); void p.then((v) => { console.log("a", v, v! + 1, a.isIdle); });
const b = batch(async (rs: readonly [string, number][]) => new Map(rs.map(([k, n]) => [k, n] as [string, number])), (m, _i, k) => m.get(k)?.toFixed(1));
const q = b.call("k", 3); b.flush(); void q.then((v) => { console.log("b", v, v?.length); });
// The same, answering a dictionary of async functions.
type Later<P extends any[], R> = Record<string, (...params: P) => Promise<R>>;
type Two<I> = { readonly call: (x: I) => void; readonly flush: () => void };
function two<I>(run: (xs: readonly I[]) => void): Two<I> { const held: I[] = []; return { call: (x: I) => { held.push(x); }, flush: () => { run(held); } }; }
function later<P extends any[], B, R>(callback: (rs: readonly P[]) => Promise<B>, extractor: (b: B, i: number, ...p: P) => R): Later<P, R> {
  const inner = two((rs: readonly Req<P, R>[]) => {
    void callback(rs.map(({ params }) => params)).then((b) => { for (const [i, { params, done }] of rs.entries()) { done(extractor(b, i, ...params)); } });
  });
  const answers: Record<string, (...params: P) => Promise<R>> = { call: async (...params: P) => new Promise<R>((resolve) => { inner.call({ params, done: resolve }); inner.flush(); }) };
  return answers;
}
const c = later(async (rs: readonly [number][]) => rs.map(([n]) => n * 2), (b, i) => b[i]);
const s = c.call!(5); void s.then((v) => { console.log("c", v, v! + 1); });
const d = later(async (rs: readonly [string, number][]) => new Map(rs.map(([k, n]) => [k, n] as [string, number])), (m, _i, k) => m.get(k)?.toFixed(1));
const t = d.call!("k", 3); void t.then((v) => { console.log("d", v, v?.length); });
