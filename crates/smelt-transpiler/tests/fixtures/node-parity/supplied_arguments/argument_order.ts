function t(s: string): any {
  console.log("ev", s);
  return s;
}
function f(a: string = t("da"), b: string = t("db"), ...r: string[]) {
  return [a, b, r.length].join();
}
console.log(f(t("1")));
console.log(f(t("u") && undefined, t("2"), t("3")));
console.log((f as any)(...[t("s1"), undefined], t("s2")));
const o = {
  get m() {
    console.log("get m");
    return f;
  },
};
console.log(o.m(t("x")));
console.log(o.m.call(t("this"), t("y")));
console.log(o.m.bind(null, t("bb"))(t("bc")));
class A {
  constructor(a = t("ca"), b = t(a + "cb")) {
    console.log(a, b);
  }
}
new A();
new A(t("n"));
new A(undefined, t("n2"));
function g({ a = t("pa"), b = t("pb") } = {}, c = t("pc")) {
  return a + b + c;
}
console.log(g(), g({ b: "B" }), g(undefined, "C"));
function h(a: string, b: string = a + t("hb"), c: string = b + a) {
  return c;
}
const hs: any = { h };
console.log(hs.h("q"), hs.h("q", "r"), hs.h("q", undefined, "s"));
export {};
