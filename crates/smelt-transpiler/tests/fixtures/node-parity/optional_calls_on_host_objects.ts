// `receiver?.method(args)` on an absent host object: the call does not run, and
// neither do its arguments.
type Options = { signal?: AbortSignal };
let n = 0;
const next = (): string => { n += 1; return "abort"; };
function listen({ signal }: Options = {}): number {
  const handler = (): void => { n += 100; };
  signal?.addEventListener(next(), handler, { once: true });
  signal?.removeEventListener(next(), handler);
  return n;
}
console.log(listen());
const c = new AbortController();
console.log(listen({ signal: c.signal }));
c.abort(); console.log(n);
function erased(value: any): string { const got = value?.join(next()); return got === undefined ? "undefined" : String(got); }
console.log(erased(undefined), n, erased(null), n, erased(["a", "b"]), n);
type Emitter = { on?: (name: string) => number };
function typed(e?: Emitter): number { return e?.on?.(next()) ?? -1; }
console.log(typed(), n, typed({}), n, typed({ on: (s) => s.length }), n);
const nested = (o?: { signal?: AbortSignal }): boolean => { o?.signal?.addEventListener(next(), () => {}); return o?.signal?.aborted ?? false; };
console.log(nested(), nested({}), nested({ signal: c.signal }), n);
