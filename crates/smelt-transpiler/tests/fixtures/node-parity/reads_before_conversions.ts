// A getter, a `toString` or a `toJSON` that a later operand runs leaves the value an
// earlier one already read.
function pair(a: unknown, b: unknown): string { return `${a}|${b}`; }
class Box { n = 1; list = [1, 2, 3]; }
const o = new Box();
class Texted { toString(): string { o.n++; o.list[0] = o.n; return "t"; } }
class Jsoned { a = 1; toJSON(): string { o.n++; o.list[0] = o.n; return "j"; } }
class Gets { get g(): number { o.n++; o.list[0] = o.n; return 7; } }
const literal = { get g(): number { o.n++; o.list[0] = o.n; return 7; }, k: 1 };
const texts = [new Texted(), new Texted()];
console.log("join", pair(o.n, texts.join()), pair(o.list[0], texts.join("-")));
console.log("json", pair(o.n, JSON.stringify(new Jsoned())), pair(o.list[0], JSON.stringify([new Jsoned()])));
console.log("jsonget", pair(o.n, JSON.stringify(literal)), pair(o.list[0], JSON.stringify(literal)));
console.log("template", pair(o.n, `${texts[0]}`), pair(o.list[0], String(texts[0])));
console.log("spread", pair(o.n, { ...literal }.g), pair(o.list[0], { ...literal }.k));
console.log("values", pair(o.n, Object.values(literal).length), pair(o.list[0], Object.entries(literal).length));
console.log("keys", pair(o.n, Object.keys(literal).length));
const maybe: Gets | undefined = o.n > 0 ? new Gets() : undefined;
console.log("optional", pair(o.n, maybe?.g), pair(o.list[0], maybe?.g));
const rec: Record<string, number> = literal; const key: string = "g";
console.log("index", pair(o.n, rec[key]), pair(o.list[0], rec?.[key]));
console.log("sort", pair(o.n, [new Texted(), new Texted()].sort().length), pair(o.list[0], texts.toSorted().length));
console.log("clone", pair(o.n, Reflect.get(literal, "k")), pair(o.list[0], Reflect.get(literal, "g")));
const any: any = new Texted(); const store: any = { t: 5 };
console.log("key", pair(o.n, store[any]), pair(o.list[0], any in store));
console.log("number", pair(o.n, Number(any)), pair(o.list[0], any == "t"), pair(o.n, any + 1));
console.log("concat", pair(o.n, "x".concat(any)), pair(o.list[0], "tat".split(any).length));
console.log("math", pair(o.n, Math.max(any, 1)), pair(o.list[0], Number(any)));
console.log("search", pair(o.n, "t".padStart(3, any)), pair(o.n, new RegExp(any).source));
const named: any = { toString(): string { o.n++; return "k"; } };
const getting: any = { get a(): string { o.n++; return "1"; } };
console.log("nested", pair(o.n, JSON.stringify({ deep: [new Jsoned()] })));
console.log("descriptor", pair(o.n, Object.getOwnPropertyDescriptor({ k: 1 }, named)?.value));
console.log("structured", pair(o.n, structuredClone(getting).a));
const init: RequestInit = { get method(): string { o.n++; return "PUT"; } };
const answer: ResponseInit = { get status(): number { o.n++; return 201; } };
const params: Record<string, string> = { get a(): string { o.n++; return "1"; } };
console.log("request", pair(o.n, new Request("http://a.b/", init).method));
console.log("response", pair(o.n, new Response("x", answer).status));
console.log("search", pair(o.n, new URLSearchParams(params).toString()));
console.log("headers", pair(o.n, new Headers(params).get("a")));
class Local { toLocaleString(): string { o.n++; return "l"; } }
const local = new Local(); const untyped: any = local; const some: Local | undefined = o.n > 0 ? local : undefined;
console.log("locale", pair(o.n, local.toLocaleString()), pair(o.n, untyped.toLocaleString()), pair(o.n, some?.toLocaleString()));
export {};
