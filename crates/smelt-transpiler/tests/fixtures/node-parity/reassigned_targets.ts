function pick(n: number): string | number { return n > 2 ? n : "s" + n; }
function head(n: number, items: (string | number)[]): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  for (p of items) { if (p === 9) break; }
  return typeof p + p;
}
function inner(n: number, items: (string | number)[]): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  let seen = "";
  for (let at = 0; at < 2; at++) { seen += typeof p; for (p of items) { seen += "."; } }
  return seen + typeof p + p;
}
function parts(n: number, times: number): string {
  let p: string | number = pick(n); let q = "";
  if (typeof p !== "string") return "early";
  while (times-- > 0) { q += typeof p; [p, q] = [times, q + "!"]; }
  return typeof p + p + q;
}
function named(n: number, items: { v: string | number }[]): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  for (const item of items) ({ v: p } = item);
  return typeof p + p;
}
function keyed(n: number, of: Record<string, number>): string {
  let p: string | number = pick(n);
  if (typeof p !== "number") return "early";
  for (p in of) { if (p === "b") break; }
  return typeof p + p;
}
function straight(n: number, c: boolean): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  if (c) [p] = [4];
  return typeof p + p;
}
function chosen(n: number, k: string): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  switch (k) { case "a": [p] = [1]; break; case "b": ({ p } = { p: 2 }); break; }
  return typeof p + p;
}
console.log(head(1, [4, 9, 5]), head(1, []), head(1, ["k"]), inner(1, [3, 4]), inner(1, []));
console.log(parts(1, 2), parts(1, 0), named(1, [{ v: 8 }]), named(1, []), keyed(5, { a: 1, b: 2, c: 3 }), keyed(5, {}));
console.log(straight(1, true), straight(1, false), chosen(1, "a"), chosen(1, "b"), chosen(1, "c"));
function counted(xs: number[] | null): string {
  if (xs === null) return "early";
  let seen = "";
  for (let at = xs.length; at > 0; at--) { seen += at; xs = null; }
  return seen + (xs === null ? "gone" : "kept" + xs.length);
}
function walked(xs: Record<string, number> | null): string {
  if (xs === null) return "early";
  let seen = "";
  for (const key in xs) { seen += key; xs = null; }
  return seen + (xs === null ? "gone" : "kept");
}
console.log(counted([1, 2]), counted([]), counted(null), walked({ a: 1, b: 2 }), walked({}));
function visited(value: string[] | number): string {
  let said = "";
  if (typeof value === "object") {
    for (const item of value) { said += item.toUpperCase(); value = 1; }
  }
  return said + typeof value;
}
function spelled(value: string[] | number): string {
  let said = "";
  if (typeof value !== "number") {
    for (let i = value.length, first = value[0]; i > 0; i--) { said += first + i; value = i; }
  }
  return said + typeof value;
}
console.log(visited(["a", "b"]), visited(3), spelled(["a", "b"]), spelled(3));
