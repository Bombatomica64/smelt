// An empty default is one arm of its union, and `null` keeps its own value.
type Opt = { a?: number; b?: string };
type U = { kind: "x"; n?: number } | string[];
function s1(x: string | null = ""): string { return typeof x + JSON.stringify(x); }
function s2(x: string | number = ""): string { return typeof x + JSON.stringify(x); }
function s3(x: number | string = ""): string { return typeof x + JSON.stringify(x); }
function b1(x: boolean | string = false): string { return typeof x + JSON.stringify(x); }
function b2(x: boolean | null = false): string { return typeof x + JSON.stringify(x); }
function l1(x: string | string[] = []): string { return typeof x + JSON.stringify(x); }
function l2(x: string[] | null = []): string { return typeof x + JSON.stringify(x); }
function l3(x: U = []): string { return typeof x + JSON.stringify(x); }
function l4(x: readonly number[] = []): string { return typeof x + JSON.stringify(x); }
function o1(x: Opt | null = {}): string { return typeof x + JSON.stringify(x); }
function o2(x: Opt = {}): string { return typeof x + JSON.stringify(x); }
function o3(x: Opt | string = {}): string { return typeof x + JSON.stringify(x); }
function o4(x: Record<string, number> | number = {}): string { return typeof x + JSON.stringify(x); }
function n1(x: Opt | null = null): string { return typeof x + JSON.stringify(x); }
function m1(x: Map<string, number> | string = new Map()): string { return typeof x; }
function m2(x: Set<string> | null = new Set()): string { return typeof x + String(x === null); }
console.log(s1(), s1(undefined), s1(null), s1("a"));
console.log(s2(), s2(undefined), s2(1), s3(), s3(undefined), s3("q"));
console.log(b1(), b1(undefined), b1("z"), b2(), b2(undefined), b2(null), b2(true));
console.log(l1(), l1(undefined), l1("k"), l2(), l2(undefined), l2(null), l3(), l3(undefined), l4(), l4(undefined));
console.log(o1(), o1(undefined), o1(null), o1({ a: 1 }), o2(), o2(undefined), o3(), o3(undefined), o3("m"), o4(), o4(undefined), o4(3));
console.log(n1(), n1(undefined), n1(null), n1({ b: "t" }), m1(), m1(undefined), m1("v"), m2(), m2(undefined), m2(null));
function sized(x: Map<string, number> | string = new Map([["a", 1]])): string { return typeof x === "string" ? x : String(x.size); }
function counted(x: Set<string> | string = new Set(["a"])): string { return typeof x === "string" ? x : String(x.size); }
let held: Map<string, number> | string = new Map();
const opt: { v?: Map<string, number> | string } = {};
const got = opt.v ?? new Map<string, number>();
console.log(sized(), counted(), sized("q"), counted("w"), typeof held, typeof got);
held = "z"; console.log(held);
let maybe: Map<string, number> | string | undefined = new Map(); let gone: Map<string, number> | null = new Map([["k", 2]]);
console.log(typeof maybe, gone?.size); maybe = undefined; gone = null; console.log(typeof maybe, gone);
