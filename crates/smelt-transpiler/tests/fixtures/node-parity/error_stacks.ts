class HttpError extends Error {
  status: number;
  constructor(status: number, message: string) { super(message); this.status = status; this.name = "HttpError"; }
}
class Plain extends TypeError {}
class Wrapped extends Error { constructor(m: string, o?: ErrorOptions) { super(m, o); } }
const first = (e: { stack?: string }) => (e.stack ?? "none").split("\n")[0];
const e = new Error("boom");
console.log(first(e), first(new TypeError("t")), first(new Error()), first(new RangeError("")));
console.log(first(new HttpError(404, "gone")), first(new Plain("p")), first(new Plain()));
console.log(first(new Error("two\nlines")), e.stack!.startsWith("Error: boom"), e.stack!.includes("Error: boom\n"));
e.message = "later"; e.name = "Other";
console.log(first(e), String(e));
console.log(first(new AggregateError([1], "many")), first(new DOMException("m", "AbortError")));
const log = (err: unknown) => { if (err instanceof Error) console.log(err.stack?.split("\n")[0], typeof err.stack, "cause" in err); };
try { JSON.parse("{"); } catch (x) { if (x instanceof Error) console.log(x.stack!.startsWith("SyntaxError: "), "cause" in x); }
try { null as unknown as string; (undefined as any).a; } catch (x) { log(x); }
try { throw new HttpError(1, "h"); } catch (x) { log(x); }
try { decodeURIComponent("%"); } catch (x) { log(x); }
try { new AbortController().signal.throwIfAborted(); AbortSignal.abort().throwIfAborted(); } catch (x) { log(x); }
const without: ErrorOptions = {};
const withU: ErrorOptions = { cause: undefined };
const withC: ErrorOptions = { cause: e };
const none: ErrorOptions | undefined = Math.random() > 2 ? {} : undefined;
for (const o of [without, withU, withC, none]) {
  const x = new Error("m", o); const w = new Wrapped("m", o);
  console.log("cause" in x, Object.hasOwn(x, "cause"), "cause" in w, Object.hasOwn(w, "cause"), x.cause === w.cause);
}
console.log("cause" in new Error("m", { cause: undefined }), "cause" in new Error("m"), "cause" in new Wrapped("m"), "cause" in new HttpError(1, "m"));
console.log("stack" in e, Object.keys(new HttpError(1, "k")), Object.getOwnPropertyNames(new Error("m", without)));
const json = { stack: e.stack!.length > 0, text: `${e.stack}`.slice(0, 11) };
console.log(json);
e.stack = "mine"; console.log(e.stack, first(e));
const frames = new Error("f").stack!.split("\n").slice(1);
console.log(frames.length > 0, frames.every((f) => f.trimStart().startsWith("at ")));
