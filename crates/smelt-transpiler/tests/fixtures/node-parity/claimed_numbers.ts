export {};
type Loose<T> = T extends any[] ? T[number] : T;
function lied<T>(v: unknown): Loose<T> { return v as Loose<T>; }
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
interface User { name: string; age: number; admin: boolean }
const user = { admin: true } as User;
const full: User = { name: "li", age: 41, admin: false };
function tried(what: string, run: () => unknown): void {
  try { console.log(what, run()); } catch (error) { console.log(what, "threw", error instanceof TypeError); }
}
// An absent number, and a value that is none.
tried("null + 1", () => lied<number>(null) + 1);
tried("true + 1", () => lied<number>(true) + 1);
tried("undefined + 1", () => get(user, "age") + 1);
tried("1 + undefined", () => 1 + get(user, "age"));
tried("both", () => get(user, "age") + get(full, "age"));
tried("undefined > 1", () => get(user, "age") > 1);
tried("undefined <= 1", () => get(user, "age") <= 1);
tried("null < 1", () => lied<number>(null) < 1);
tried("text * 2", () => lied<number>("21") * 2);
tried("text - 2", () => lied<number>("21") - 2);
tried("null / 2", () => lied<number>(null) / 2);
tried("undefined % 2", () => get(user, "age") % 2);
tried("null ** 2", () => lied<number>(null) ** 2);
tried("Math.max", () => Math.max(get(user, "age"), 1));
tried("Math.floor", () => Math.floor(get(user, "age")));
tried("Math.sqrt", () => Math.sqrt(lied<number>("9")));
tried("Math.abs", () => Math.abs(lied<number>(null)));
tried("Math.hypot", () => Math.hypot(lied<number>("3"), 4));
tried("minus", () => -get(user, "age"));
tried("minus null", () => -lied<number>(null) + 1);
tried("plus", () => +get(user, "age"));
tried("plus text", () => +lied<number>("5"));
tried("increment", () => { let n = get(user, "age"); n++; return n; });
tried("add to", () => { let n = lied<number>(null); n += 2; return n; });
tried("or a number", () => (user.admin ? get(user, "age") : 1) - 1);
// Where text takes it, it is text.
tried("template", () => `${get(user, "age")} years`);
tried("text +", () => "age: " + get(user, "age"));
tried("+ text", () => get(user, "name") + "!");
// A number that is there.
tried("sum", () => get(full, "age") + 1);
tried("compared", () => get(full, "age") > 40);
// Read twice: the test takes any value, the method needs a number.
tried("twice", () => { const n = get(user, "age"); console.log("n", n); return n.toFixed(1); });
// Any other operation of numbers converts too.
tried("not", () => ~get(user, "age"));
tried("or 0", () => lied<number>("7") | 0);
tried("shift", () => get(user, "age") >> 1);
tried("isNaN", () => isNaN(get(user, "age")));
tried("Number", () => Number(get(user, "age")));
tried("slice", () => "abc".slice(get(user, "age")));
tried("repeat", () => "ab".repeat(lied<number>("2")));
tried("digits", () => (1.25).toFixed(get(user, "age")));
tried("list slice", () => [1, 2].slice(get(user, "age")).length);
tried("index", () => [1, 2][get(user, "age")]);
tried("switch", () => { switch (get(user, "age")) { case 1: return "one"; default: return "other"; } });
tried("toFixed", () => get(user, "age").toFixed(1));
