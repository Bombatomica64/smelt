// Errors made, passed on and read in every way a declared type allows.
class ParseError extends Error {
  line: number;
  constructor(message: string, line: number) { super(message); this.name = "ParseError"; this.line = line; }
  describe(): string { return this.name + "@" + this.line; }
}
class Quiet extends Error { override toString(): string { return "quiet"; } }
type Result<T> = { ok: true; value: T } | { ok: false; error: Error };
function parse(s: string): Result<number> {
  const n = Number(s);
  if (Number.isNaN(n)) return { ok: false, error: new ParseError("not a number: " + s, 3) };
  return n < 0 ? { ok: false, error: new RangeError("negative") } : { ok: true, value: n };
}
for (const s of ["1", "x", "-1"]) {
  const r = parse(s);
  if (r.ok) console.log(r.value);
  else if (r.error instanceof ParseError) console.log(r.error.describe(), r.error.line);
  else console.log(r.error.name, r.error.message);
}
function describe(e: TypeError | RangeError | string | null): string {
  if (e === null) return "null";
  if (typeof e === "string") return e;
  return e instanceof TypeError ? "T " + e.message : "R " + e.message;
}
console.log(describe(new TypeError("a")), describe(new RangeError("b")), describe("c"), describe(null));
function isParse(e: unknown): e is ParseError { return e instanceof ParseError; }
const some: Error = new ParseError("p", 9);
if (isParse(some)) console.log(some.line);
const extra = Object.assign(new Error("with code"), { code: "ENOENT" });
console.log(extra.message, extra.code, extra instanceof Error);
console.log((some as any).line, (some as Error & { line: number }).line);
console.log(some.constructor === ParseError, some.constructor.name, new TypeError("q").constructor.name);
function rejectLater(): Promise<number> { return new Promise<number>((_, reject: (e: Error) => void) => { reject(new RangeError("later")); }); }
try { await rejectLater(); } catch (e) { console.log((e as Error).message, (e as Error)?.name); }
try { throw undefined; } catch (e) { console.log((e as Error)?.message, e instanceof Error); }
try { throw "text"; } catch (e) { console.log((e as Error).message, String(e)); }
try { try { throw null; } catch (e) { console.log((e as Error).message); } } catch (e) { console.log(e instanceof TypeError); }
console.log(String(new Quiet("x")), `${new Quiet("y")}`);
const asError: Error = new Quiet("z"); console.log(String(asError), asError.toString());
const list: (Error | undefined)[] = [undefined, some]; console.log(list.filter((e) => e !== undefined).length, list[1]?.message);
let last: Error | undefined; function note(e: Error) { last = e; } note(some); console.log(last === some, last?.name);
console.log({ e: new TypeError("printed").message, n: [some].length });
const grouped = new Map<Error, number>([[some, 1]]); console.log(grouped.get(some), grouped.has(new Error("p")));
function generic<T extends Error>(e: T): T { e.message = e.message + "!"; return e; }
console.log(generic(new ParseError("g", 1)).line, generic(new TypeError("h")).message, generic(some) === some, some.message);
const copy = { ...some }; console.log(Object.keys(copy).join(","));
const clone = structuredClone(new RangeError("cl")); console.log(clone instanceof RangeError, clone.message);
const err = new Error("no args"); err.stack = "custom"; console.log(err.stack);
const none = new Error(); console.log(none.message === "", String(none));
const called = Error("called"); console.log(called.message, called instanceof Error);
const calledType = TypeError("ct"); console.log(calledType.name, calledType instanceof TypeError);
console.log(Object.prototype.toString.call(err), typeof err, "message" in err, err.hasOwnProperty("message"));
const dom = new DOMException("stop", "AbortError"); const seen: Error = dom; console.log(seen.name, seen.message, seen instanceof DOMException);
const nested = new Error("top", { cause: new Error("mid", { cause: "root" }) });
let c: unknown = nested; const chain: string[] = []; while (c instanceof Error) { chain.push(c.message); c = c.cause; } console.log(chain.join(">"), c);
function wrap(message?: string, options?: ErrorOptions): Error { return new Error(message, options); }
console.log(wrap().message === "", wrap("w", { cause: 1 }).cause, wrap("w").cause);
const plain = new Error("p");
const caused = new Error("c", { cause: 1 });
const options: ErrorOptions = { cause: "why" };
const given = new Error("g", options);
const without = new Error("w", {});
console.log("cause" in plain, "cause" in caused, "cause" in given, "cause" in without);
console.log(plain.cause, caused.cause, given.cause, without.cause);
console.log(Object.hasOwn(plain, "cause"), Object.hasOwn(caused, "cause"));
console.log("stack" in plain, "name" in plain, "message" in plain, Object.hasOwn(plain, "name"));
const u: unknown = plain;
console.log(typeof u === "object" && u !== null && "cause" in u);
console.log(Object.getOwnPropertyNames(caused).filter((n) => n !== "stack").sort().join());
