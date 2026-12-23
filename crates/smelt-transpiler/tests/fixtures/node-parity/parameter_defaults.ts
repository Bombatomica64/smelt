// A parameter takes its default for an omitted argument and for `undefined`,
// whatever the default is and whatever pattern the parameter binds.
{
  type O = { a?: number };
  function s1(s: string = ""): string { return "[" + s + "]"; }
  const a1 = (s: string = ""): string => "[" + s + "]";
  const l1 = (xs: number[] = []): number => xs.length;
  const o1 = (o: O = {}): string => JSON.stringify(o);
  const b1 = (b: boolean = false): string => String(b);
  class C { constructor(readonly s: string = "") {} m(xs: number[] = []): number { return xs.length; } }
  function go(s: string | undefined, xs: number[] | undefined, o: O | undefined, b: boolean | undefined): string {
    return s1(s) + a1(s) + l1(xs) + o1(o) + b1(b) + new C(s).s + new C().m(xs);
  }
  console.log(go(undefined, undefined, undefined, undefined), go("q", [1], { a: 1 }, true));
  const v1: (s?: string) => string = s1; const v2: (s?: string) => string = a1; const v3: (s?: string) => string = (s = "") => "<" + s + ">";
  console.log(v1(), v1("x"), v2(undefined), v2("y"), v3(), v3("z"));
  function call(f: (s?: string) => string, s?: string): string { return f(s) + f(); }
  console.log(call(s1), call(a1, "k"), call((s = "") => "(" + s + ")"), call(function (s = "") { return "{" + s + "}"; }, "w"));
  const local = (s?: string): string => { const inner = (t: string = "") => t + "!"; function decl(t: string = "") { return t + "?"; } return inner(s) + decl(s); };
  console.log(local(), local("i"));
  console.log([undefined, "a"].map((x) => s1(x)).join(","));
}
{
  type Opts = { a?: number; b?: string };
  const arrow = (s: string, { a = 1, b = "b" }: Opts = {}): string => s + a + b;
  const filled = (s: string, { a = 1, b = "b" }: Opts = { a: 5 }): string => s + a + b;
  function decl(s: string, { a = 1, b = "b" }: Opts = { a: 6 }): string { return s + a + b; }
  const expr = (s: string, { a = 1 }: Opts = { a: 7 }): string => s + a;
  const pair = ([x, y]: [number, number] = [3, 4]): number => x * 10 + y;
  class K { constructor(readonly s: string, { a = 1 }: Opts = { a: 8 }) { this.n = a; } n: number; m({ b = "q" }: Opts = { b: "w" }): string { return b + this.n; } }
  function outer(o?: Opts): string { return arrow("o", o) + filled("o", o) + decl("o", o) + expr("o", o); }
  console.log(arrow("x"), filled("x"), decl("x"), expr("x"), pair(), pair([1, 2]));
  console.log(arrow("x", { a: 2 }), filled("x", {}), decl("x", { b: "z" }), expr("x", undefined));
  console.log(outer(), outer({ a: 9 }));
  console.log(new K("s").n, new K("s").m(), new K("s", { a: 2 }).m({}));
  let calls = 0;
  const counted = ({ a = 1 }: Opts = { a: ++calls }): number => a;
  console.log(counted(), counted({ a: 50 }), counted(), calls);
  const named = function (s: string, { a = 1, b = "b" }: Opts = { a: 4 }): string { return s + a + b; };
  console.log(named("f"), named("f", { b: "c" }), named("f", undefined));
}
