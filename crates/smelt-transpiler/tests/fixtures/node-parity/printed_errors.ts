class HttpError extends Error { status = 404; constructor(m: string) { super(m); this.name = "HttpError"; } }
class Bare extends Error {}
class Odd extends TypeError { info = { a: [1, 2] }; }
console.log(new Error("boom")); console.log(new TypeError("")); console.log(new Error());
console.log(new HttpError("gone")); console.log(new Bare("b")); console.log(new Odd("o"));
console.log({ e: new Error("in") }); console.log([new RangeError("r")]); console.log({ a: { b: { c: new Error("deep") } } });
console.log(new Error("outer", { cause: new Error("inner") })); console.log(new Error("c", { cause: "why" })); console.log(new Bare("m", { cause: 1 }));
console.log(new AggregateError([new Error("one"), 2], "many"));
const e = new Error("x"); Object.assign(e, { code: "E1", n: 2 }); console.log(e);
const n = new Error("x"); n.name = "Named"; console.log(n);
const s = new Error("x"); s.stack = "only text"; console.log(s); s.stack = undefined; console.log(s);
console.log("text", new Error("arg")); console.log(`${new Error("t")}`); console.log("%s|%o", new Error("fmt"), 1);
const u: unknown = new HttpError("unknown"); console.log(u);
