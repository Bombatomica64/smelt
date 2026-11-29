// Decision B1: an optional field whose key presence the program observes keeps
// `{ f: undefined }` apart from `{}`; a union with an optional discriminant
// keeps typed arms and narrows by it.
type Input = { type?: "one" } | { type: "two" };

function kind(input: Input): string {
  if (input.type === "two") return "two";
  if (input.type === "one") return "one";
  return "none";
}

// An absent optional discriminant is not "one", so `!==` keeps its arm.
function notOne(input: Input): string {
  if (input.type !== "one") return "not-one:" + String(input.type);
  return "is-one";
}

function absent(input: Input): string {
  if (input.type === undefined) return "undef";
  return "set:" + input.type;
}

function hasKey(input: Input): boolean {
  return "type" in input;
}

const inputs: Input[] = [{ type: "one" }, { type: "two" }, {}, { type: undefined }];
for (const x of inputs) {
  console.log(kind(x), notOne(x), absent(x), hasKey(x), Object.keys(x).join(","), JSON.stringify(x));
}

// A pattern matcher over an erased view tests presence with a dynamic key.
function matches(value: unknown, pattern: Record<string, unknown>): boolean {
  if (typeof value !== "object" || value === null) return false;
  return Object.keys(pattern).every((k) => k in value && (value as Record<string, unknown>)[k] === pattern[k]);
}
function viaMatcher(input: Input): string {
  if (matches(input, { type: "one" })) return "one";
  if (matches(input, { type: "two" })) return "two";
  if (matches(input, { type: undefined })) return "undefined-key";
  return "no-key";
}
for (const x of inputs) console.log("matcher", viaMatcher(x));

// A union observed ONLY through the erased matcher: its values reach an
// `unknown` slot, where a dynamic `k in value` sees their keys.
type Mark = { mark?: "x" } | { mark: "y" };
const marks: Mark[] = [{ mark: "x" }, {}, { mark: undefined }, { mark: "y" }];
for (const m of marks) {
  console.log("mark", matches(m, { mark: undefined }), matches(m, { mark: "x" }));
}

interface Opts {
  mode?: "fast" | "slow";
  label?: string;
  n: number;
}

function show(o: Opts): void {
  console.log("mode" in o, Object.keys(o).join("|"), Object.hasOwn(o, "label"), o.mode ?? "default");
}
show({ n: 1 });
show({ mode: undefined, n: 2 });
show({ mode: "fast", label: undefined, n: 3 });

// A spread copies only the keys its source carries.
const withUndefined: Opts = { mode: undefined, n: 1 };
const bare: Opts = { n: 2 };
const copied: Opts = { ...withUndefined };
const merged: Opts = { mode: "slow", ...bare };
const overridden: Opts = { mode: "slow", ...withUndefined };
console.log("spread", "mode" in copied, Object.keys(copied).join("|"));
console.log("merged", merged.mode, "mode" in merged);
console.log("overridden", String(overridden.mode), "mode" in overridden);
for (const k in withUndefined) console.log("for-in", k);

// A write makes the key present; `delete` removes it.
const w: Opts = { n: 5 };
console.log("w0", "mode" in w, Object.keys(w).join("|"));
w.mode = undefined;
// (A written key goes last in JavaScript; records keep declaration order, so sort.)
console.log("w1", "mode" in w, String(w.mode), Object.keys(w).sort().join("|"));
w.mode = "slow";
console.log("w2", "mode" in w, w.mode);
delete w.mode;
console.log("w3", "mode" in w, String(w.mode));

// A record whose presence no construct observes reads as before.
interface Plain {
  a?: number;
  b: string;
}
const p: Plain = { b: "x" };
console.log("plain", p.a ?? -1, p.b);
