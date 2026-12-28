// A default that is itself undefined leaves the parameter undefined.
type O = { domain?: string; n?: number | null };
type Bag = O & Record<string, unknown>;
function a(o: O, tail: string | undefined = o.domain): string { return String(tail); }
function b(o: O, tail = o.domain): string { return `${tail}` + (tail === undefined); }
function c(o: Bag, tail: string | undefined = o.domain): string { return String(tail) + typeof tail; }
function d(o: Bag, tail = o.domain): string { return String(tail) + (tail?.length ?? "none"); }
function e(o: O, n: number | null | undefined = o.n): string { return String(n); }
const f = (xs: string[], first: string | undefined = xs.find((x) => x > "b")): string => String(first);
class K { v?: string; constructor(v: string | undefined = undefined) { this.v = v; } get(w: string | undefined = this.v) { return String(w); } }
console.log(a({}), a({ domain: "x" }), a({}, "y"), a({ domain: "x" }, undefined));
console.log(b({}), b({ domain: "x" }), b({}, "y"));
console.log(c({}), c({ domain: "x" }), c({}, "y"));
console.log(d({}), d({ domain: "xyz" }), d({}, "y"));
console.log(e({}), e({ n: null }), e({ n: 3 }), e({ n: 3 }, null), e({}, undefined), e({}, 4));
console.log(f([]), f(["c"]), f(["a"], "z"));
console.log(new K().get(), new K("q").get(), new K().get("r"));
export {};
