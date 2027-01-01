// What an error keeps when its type says it is one: its class, its identity, its properties.
class HttpError extends Error {
  status: number;
  constructor(message: string, status: number) { super(message); this.name = "HttpError"; this.status = status; }
}
class NotFound extends HttpError { constructor(path: string) { super("no " + path, 404); } }
function fail(kind: number): never {
  if (kind === 0) throw new NotFound("/x");
  if (kind === 1) throw new TypeError("bad", { cause: "why" });
  if (kind === 2) throw new AggregateError([new Error("one"), new RangeError("two")], "many");
  throw new Error("plain");
}
function caught(kind: number): Error {
  try { fail(kind); } catch (e) { if (e instanceof Error) return e; throw e; }
}
for (let i = 0; i < 4; i++) {
  const e = caught(i);
  console.log(e.name, e.message, String(e), e instanceof HttpError, e instanceof NotFound, e instanceof TypeError, e instanceof Error);
  console.log(JSON.stringify(e), Object.keys(e).join(","), e.cause === undefined, typeof e.stack === "string" || e.stack === undefined);
  if (e instanceof HttpError) { console.log("status", e.status + 1); e.status = 500; }
  if (e instanceof NotFound) console.log("again", e.status);
  if (e instanceof AggregateError) console.log(e.errors.length, (e.errors[1] as Error).message);
}
const first = new Error("a");
const errors: Error[] = [first, new TypeError("b"), new NotFound("c")];
console.log(errors.map((e) => e.name + ":" + e.message).join(" "), errors[0] === first, errors.indexOf(first), errors.includes(new Error("a")));
try { throw first; } catch (e) { console.log(e === first, (e as Error) === first); }
try { try { throw first; } catch (e) { throw e; } } catch (e) { console.log(e === first); }
first.message = "changed";
console.log(first.message, errors[0].message);
first.name = "Renamed";
console.log(first.name, String(first), `${first}`, first + "");
const untyped: any = first;
untyped.message = 5;
console.log(typeof (untyped.message), untyped.message);
try { console.log(first.message.toUpperCase()); } catch (e) { console.log("threw", e instanceof TypeError); }
const maybe: Error | null = errors.length > 5 ? null : errors[1];
console.log(maybe?.message, maybe !== null && maybe.name);
const either: string | Error = errors.length > 5 ? "text" : errors[2];
console.log(typeof either === "string" ? either : either.message, either instanceof HttpError);
const byName = new Map<string, Error>([["x", first]]);
console.log(byName.get("x") === first, byName.get("y") === undefined);
const record: Record<string, Error> = { k: errors[1] };
console.log(record.k.message, record.k === errors[1]);
const seen = new Set<Error>([first, first, errors[1]]);
console.log(seen.size, seen.has(first));
const withCause = new Error("outer", { cause: first });
console.log(withCause.cause === first, withCause.cause instanceof Error && withCause.cause.name);
class Box { last?: Error; set(e: Error) { this.last = e; } }
const box = new Box(); box.set(new NotFound("boxed"));
console.log(box.last?.message, box.last instanceof NotFound);
function make(C: new (m: string) => Error): Error { return new C("made"); }
console.log(make(RangeError).name, make(Error).name);
const settled = await Promise.reject(new TypeError("async")).catch((e: Error) => e.name + e.message);
console.log(settled);
const result = await Promise.allSettled([Promise.reject(new HttpError("s", 1))]);
if (result[0].status === "rejected") console.log((result[0].reason as HttpError).status);
