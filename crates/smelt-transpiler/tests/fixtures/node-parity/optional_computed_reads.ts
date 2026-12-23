// `?.[key]` on a generic element and on an erased value, with a key only known at run time.
function group<T, K extends keyof T>(xs: readonly T[], prop: K): string {
  let out = "";
  for (const item of xs) {
    const key = item?.[prop];
    out += key === undefined ? "none," : String(key) + ",";
  }
  return out;
}
const xs: any[] = [{ a: 1 }, undefined, null, { b: 2 }];
console.log(group(xs, "a"));
function at(v: unknown, k: unknown): unknown { return (v as any)?.[k as string]; }
console.log(at(null, "a"), at(undefined, 0), at([5], 0), at("xy", 1));
