function f(v: number | string | number[] | undefined): string {
  if (v === undefined) return "u";
  if (typeof v === "number") return v.toFixed(2);
  if (Array.isArray(v)) return v.join("+");
  return v.toUpperCase();
}
console.log(f(undefined), f(1), f([1, 2]), f("x"));
function g(v: string[] | [number, number] | string | undefined): string {
  if (Array.isArray(v)) {
    return "arr";
  } else {
    return v === undefined ? "none" : v.toLowerCase();
  }
}
console.log(g(["a"]), g([1, 2]), g("ABC"), g(undefined));
function h(v: boolean[] | boolean): boolean {
  if (!Array.isArray(v)) return v;
  return v.every((b) => b);
}
console.log(h(true), h([true, false]), h([]));
// Near miss: no array arm, so the failed guard proves nothing.
function k(v: number | string): string {
  if (Array.isArray(v)) return "never";
  return typeof v === "number" ? v.toFixed(1) : v;
}
console.log(k(2), k("s"));
