// An error beside other types, and one that gains properties.
type Shape = { kind: string };
function pick(value: unknown): Error | Shape {
  return value as Error | Shape;
}
function tell(value: Error | Shape): string {
  if (value instanceof Error) return "error " + value.message;
  return "shape " + value.kind;
}
type Many = Error | { a: number } | string[] | null;
function many(value: Many): string {
  if (value === null) return "null";
  if (value instanceof Error) return value.name;
  if (Array.isArray(value)) return value.join("+");
  return "a" + value.a;
}
const inputs: unknown[] = [new TypeError("t"), { kind: "square" }];
for (const input of inputs) console.log(tell(pick(input)));
const list: unknown[] = [new RangeError("r"), { a: 3 }, ["x", "y"], null];
for (const one of list) console.log(many(one as Many));
function mark(): Error {
  const err = new Error("bad");
  Object.assign(err, { status: 400 });
  return err;
}
const marked = mark();
console.log((marked as unknown as { status: number }).status, Object.keys(marked).join());
const both = Object.assign(new Error("both"), { code: "E1" });
console.log(both.code, both.message, both instanceof Error);
type Settled = { ok: true; value: number } | { ok: false; error: Error };
function run(f: () => number): Settled {
  try {
    return { ok: true, value: f() };
  } catch (error) {
    return { ok: false, error: error as Error };
  }
}
const failed = run(() => { throw new SyntaxError("nope"); });
if (!failed.ok) console.log(failed.error.name, failed.error.message, String(failed.error));
let last: Error | undefined;
console.log(last?.message);
last = new Error("set");
console.log(last?.message, last ? 1 : 0);
const byName = new Map<string, Error>([["a", new Error("ma")]]);
console.log(byName.get("a")?.message, byName.get("b")?.message);
const seen = new Set<Error>([last]);
console.log(seen.has(last), seen.has(new Error("set")));
const errorOrText: Error | string = Math.random() > 2 ? "s" : new Error("mix");
console.log(typeof errorOrText === "string" ? errorOrText : errorOrText.message);
