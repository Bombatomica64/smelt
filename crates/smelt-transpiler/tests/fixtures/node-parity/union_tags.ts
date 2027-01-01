// The tag that tells the objects of a union apart: switched on, compared, kept in a
// variable, shared by two arms, and read from a value that was untyped.
type Expr =
  | { type: "number"; value: number }
  | { type: "name"; name: string }
  | { type: "sum"; left: Expr; right: Expr }
  | { type: "call"; callee: string; args: Expr[] };
type Shape =
  | { kind: "dot" }
  | { kind: "box"; width: number }
  | { kind: "box" | "line"; length: number }
  | { kind: "*/ end" | "/* start"; text: string };
type Mode = "fast" | "slow" | "off";

const scope = new Map<string, number>([["x", 5]]);
function value(e: Expr): number {
  switch (e.type) {
    case "number": return e.value;
    case "name": return scope.get(e.name) ?? 0;
    case "sum": return value(e.left) + value(e.right);
    case "call": return e.args.map(value).reduce((a, b) => a * b, e.callee.length);
  }
}
function show(e: Expr): string {
  if (e.type === "sum") return `(${show(e.left)} + ${show(e.right)})`;
  else if (e.type === "call") return `${e.callee}(${e.args.map(show).join(", ")})`;
  const type = e.type;
  return type === "number" ? String(e.value) : type;
}
const name = (n: string): Expr => ({ type: "name", name: n });
let tree: Expr = { type: "sum", left: { type: "number", value: 1 }, right: name("x") };
for (let i = 0; i < 2; i++) tree = { type: "call", callee: "ab", args: [tree, name("y" + i), { type: "number", value: i }] };
console.log(value({ type: "sum", left: tree, right: name("x") }), show(tree));
console.log(JSON.stringify(tree));
console.log(tree);

// Fall-through, a default in the middle, and arms that share a tag.
function steps(s: Shape): string {
  const found: string[] = [];
  switch (s.kind) {
    case "dot": found.push("dot");
    case "line": found.push("line or dot"); break;
    default: found.push("default:" + s.kind);
    case "box": found.push("width" in s ? "width" : "length" in s ? "length" : "neither");
  }
  return found.join();
}
const shapes: Shape[] = [
  { kind: "dot" }, { kind: "box", width: 2 }, { kind: "box", length: 3 }, { kind: "line", length: 4 },
  { kind: "*/ end", text: "a" }, { kind: "/* start", text: "b" },
];
for (const shape of shapes) {
  const kind = shape.kind;
  let label = "";
  switch (kind) { case "*/ end": label = "end"; break; case "/* start": label = "start"; break; default: label = kind.toUpperCase(); }
  console.log(steps(shape), label, typeof kind, kind.length);
}

// A value that was untyped and one that went through a generic.
function same<T>(x: T): T { return x; }
const parsed: Shape = JSON.parse('{"kind":"line","length":9}');
const loose: any = { kind: "box", width: 7 };
console.log(steps(parsed), steps(loose), steps(same<Shape>({ kind: "dot" })));
loose.kind = "dot";
console.log(steps(loose), (loose as Shape).kind === "dot");

// A switch on a plain string: nothing but the very text is a case.
function unit(text: string | undefined): number {
  switch (text) {
    case "": return 0;
    case "s": return 1;
    case "secs": return 2;
    case "é": return 3;
    case "😀": return 4;
    case "\uD83D": return 5;
    case "\uFFFD": return 6;
    case "/*": return 7;
    case "*/": return 8;
    case "/*/": return 9;
    case "a\nb": return 10;
    case undefined: return 11;
    default: return -1;
  }
}
console.log(["", "s", "sec", "secs", "é", "e\u0301", "😀", "\uD83D", "\uDE00", "\uFFFD", "/*", "*/", "/*/", "a\nb", undefined].map(unit).join());

// A written tag, and the texts as the keys of a map and a set.
interface Job { mode: Mode; n: number }
const job: Job = { mode: "off", n: 0 };
for (const next of ["fast", "slow", "off"] as const) {
  switch (job.mode) { case "off": job.n += 1; job.mode = next; break; case "fast": job.n += 10; job.mode = next; break; case "slow": job.n += 100; job.mode = next; }
}
console.log(job.mode, job.n);
const counts = new Map<Mode, number>();
for (const mode of ["slow", "fast", "slow"] as Mode[]) counts.set(mode, (counts.get(mode) ?? 0) + 1);
console.log([...counts.entries()].join("|"), counts.has("off"), [...new Set<Mode>(["off", "fast", "off"])].join());

// A case that writes the very variable, and one that hands it on.
function after(text: string, more?: string): string {
  switch (text) { case "a": text = "b"; break; case "b": text += "!"; break; default: text = text.repeat(2); }
  switch (more) { case "x": more = undefined; break; case undefined: more = text; break; default: more = [more, text].join(); }
  return `${text}/${more}`;
}
console.log(after("a"), after("b", "x"), after("cd", "y"));
