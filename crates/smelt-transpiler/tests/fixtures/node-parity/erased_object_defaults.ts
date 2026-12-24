// Defaults and reads of an object type that is held erased: an intersection with a dictionary.
type Part = { partitioned: true; secure: true } | { partitioned?: boolean; secure?: boolean };
type Opts = { domain?: string; path?: string } & Part & Record<string, unknown>;
let made = 0;
function fresh(): Opts { made += 1; return { domain: "made" + made }; }
function decl(n: string, o: Opts = {}, tail = o.domain): string { return n + String(o.domain) + String(tail); }
const arrow = (o: Opts = fresh()): string => String(o.domain);
const contextual: (v: unknown, w?: unknown) => string = (v = 5, w = "w") => String(v) + String(w);
class Box {
  constructor(public opts: Opts = fresh(), private v: unknown = "v") {}
  read(o: Opts = this.opts): string { return String(o.domain) + String(this.v) + String(o === this.opts); }
}
function captured(o: Opts = fresh()): () => string { return () => String(o.domain); }
function reassigned(o: Opts = {}): string { if (!o.domain) o = { domain: "again" }; return String(o.domain); }
function apply(f: (o?: Opts) => string): string { return f() + f(undefined) + f({ domain: "z" }); }
function* gen(o: Opts = fresh()) { yield String(o.domain); }
async function later(o: Opts = fresh()): Promise<string> { return String(o.domain); }
function pattern({ domain = "none", path }: Opts = fresh()): string { return domain + String(path); }
console.log(decl("a"), decl("b", undefined), decl("c", { domain: "d" }), decl("e", { domain: "d" }, "t"));
console.log(arrow(), arrow(undefined), arrow({ domain: "x" }), made);
console.log(contextual(undefined), contextual(null, null), contextual(1, undefined));
const box = new Box(); const own = new Box({ domain: "own" }, null);
console.log(box.read(), own.read(), own.read({ domain: "other" }), new Box(undefined, undefined).read());
console.log(captured()(), captured({ domain: "c" })(), reassigned(), reassigned({ domain: "kept" }));
console.log(apply(arrow));
console.log([...gen()], [...gen({ domain: "g" })], pattern(), pattern({}), pattern({ path: "/" }));
later().then((v) => console.log(v, made));
