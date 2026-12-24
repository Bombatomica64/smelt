interface Box { inner: { n: number }; tag?: string; items: number[] }
function opt(v: unknown): number | undefined { return (v as Box | undefined)?.inner.n; }
function tagOf(v: unknown): string { return (v as Box)?.tag ?? "none"; }
function hard(v: unknown): string { try { return String((v as Box).inner.n); } catch (e) { return (e as Error).message; } }
function deep(v: unknown): string { try { return String((v as Box).items[1]); } catch (e) { return (e as Error).message; } }
function put(v: unknown): string { try { (v as { seen: boolean }).seen = true; return JSON.stringify(v); } catch (e) { return (e as Error).message; } }
console.log(opt({ inner: { n: 3 } }), opt(undefined), opt(null));
console.log(tagOf({ tag: "a" }), tagOf({}), tagOf(undefined));
console.log(hard({ inner: { n: 4 } }), hard(undefined), hard(null), hard({}));
console.log(deep({ items: [1, 2] }), deep({ items: [1] }), deep({}));
console.log(put({ a: 1 }));
interface Responder { getResponse: () => string }
interface Meth { name: string; hello(p: string): string; count?: number }
function describe(this: { status: number }): string { return "resp " + this.status; }
class Exc { status: number = 504; getResponse: () => string = describe; }
class Greeter { name = "G"; count = 0; hello(p: string) { this.count++; return p + this.name; } }
function respond(err: unknown): string { return (err as Responder).getResponse(); }
console.log(respond(new Exc()));
function greet(o: unknown): string { const m = o as Meth; return m.hello("hi ") + (o as Meth).hello("yo ") + (o as { hello(p: string): string }).hello("in "); }
const g = new Greeter();
console.log(greet(g), g.count);
console.log(greet({ name: "lit", hello(p: string): string { return p + "lit"; } }));
function greeting(o: unknown): string { return (o as { hello?: (p: string) => string }).hello?.("o ") ?? "none"; }
console.log(greeting(g), greeting({}));
function code(e: unknown): string { return String((e as { code: string }).code); }
console.log(code({ code: "ENOENT" }), code({}), code(new Error("x")), code("str"));
function msg(e: unknown): string | undefined { return (e as { message?: string }).message; }
console.log(msg(new Error("boom")), msg({}), msg({ message: "m" }));
function isThenable(value: unknown): boolean { return !!(value as { then?: Function })?.then; }
console.log(isThenable(Promise.resolve(1)), isThenable({}), isThenable(null), isThenable({ then() {} }));
function missingCode(err: unknown): boolean { return (err as { code: string }).code === "ENOENT"; }
console.log(missingCode({ code: "ENOENT" }), missingCode({}), missingCode(new Error("x")), missingCode("s"));
interface Coded { code: string; n?: number }
function missing(err: unknown): boolean { return (err as Coded).code === "ENOENT"; }
console.log(missing({ code: "ENOENT" }), missing({}), missing(new Error("x")), missing("s"));
