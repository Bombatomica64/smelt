// Defaults of parameters whose value is erased.
type Loose = any;
function rec(name: string, opt: Loose = {}): string { return name + typeof opt + String(opt.a); }
const arrow = (name: string, opt: Loose = {}): string => name + typeof opt + String(opt.a);
const list = (opt: Loose = []): string => typeof opt + String(opt.length);
const text = (opt: unknown = ""): string => typeof opt;
const nil = (opt: unknown = null): string => String(opt);
const no = (opt: any = false): string => typeof opt;
function gen<T>(opt: T = {} as T): string { return typeof opt; }
class K { m(opt: Loose = {}): string { return typeof opt; } }
function fwd(name: string, opt?: Loose): string { return rec(name, opt) + arrow(name, opt); }
console.log(rec("r"), rec("r", undefined), rec("r", { a: 1 }), fwd("f"), fwd("f", undefined), fwd("f", { a: 2 }));
console.log(arrow("r"), arrow("r", undefined), list(), list(undefined), text(), text(undefined), nil(), nil(undefined), nil(3), no(), no(undefined));
console.log(gen(), new K().m(), new K().m(undefined));
const held: Array<(n: string, o?: any) => string> = [arrow, rec]; console.log(held.map((f) => f("h")).join(), held.map((f) => f("h", undefined)).join());
// A default that is not a zero value, for no argument, `undefined` and `null`.
function a(x: any = 5): string { return String(x); }
function b(x: unknown = "d"): string { return String(x); }
function made<T>(x: T = 7 as T): string { return String(x); }
const keyed = (x: any = { k: 1 }): string => typeof x + String(x === null);
const pass: any = undefined; const nul: any = null;
console.log(a(), a(undefined), a(null), a(pass), a(nul), b(), b(undefined), b(null), b(pass), b(nul));
console.log(made(), made(undefined), made(null), made(pass), made(nul), keyed(), keyed(undefined), keyed(null), keyed(pass), keyed(nul));
const mixed: Array<(x?: any) => string> = [a, b, keyed]; console.log(mixed.map((f) => f()).join(), mixed.map((f) => f(undefined)).join(), mixed.map((f) => f(null)).join());
// A generic parameter's default: a `null` that is passed is kept.
function second<T>(x: T, y: T = x): T { return y; }
class Slot<T> { constructor(readonly first: T, readonly held: T = first) {} or(d: T = this.first): T { return d; } }
const slot = new Slot<number | null>(1, null);
console.log(second<number | null>(1, null), second<number | null>(1), second<number | null>(1, undefined), second("a", "b"));
console.log(slot.held, slot.or(null), slot.or(), new Slot<string | null>("s").held);
