// `typeof record[key]` of a record read is `"undefined"` for a missing key
// (TypeScript types the read as the value type without
// `noUncheckedIndexedAccess`), in an expression and in a guard: it answered
// the value type's spelling (`"string"`) for every key, so a presence guard
// always held and read the value type's default.
function lookup(c: Record<number, string>, i: number): string {
  if (typeof c[i] === "string") {
    return "hit " + c[i];
  }
  return "miss";
}
function counted(c: Record<string, number>, k: string): string {
  return typeof c[k] !== "undefined" ? `count ${c[k]}` : "none";
}
function main(): void {
  const r: Record<number, string> = {};
  r[1] = "a";
  console.log(typeof r[5], r[5] === undefined, typeof r[1], r[1]);
  console.log(lookup(r, 1), lookup(r, 2));
  const n: Record<string, number> = { x: 0 };
  console.log(counted(n, "x"), counted(n, "y"), typeof n["y"]);
}

main();
