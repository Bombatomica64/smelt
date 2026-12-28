function pick(n: number): string | number { return n > 2 ? n : "s" + n; }
function branch(n: number, c: boolean): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  if (c) p = 7;
  return typeof p + p;
}
function both(n: number, c: boolean): string {
  let p: string | number | boolean = n > 5 ? true : pick(n);
  if (typeof p === "string") return "early";
  if (c) { p = "x"; } else { p = "yy"; }
  return p + p.length;
}
function loop(n: number, times: number): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  let seen = "";
  while (times-- > 0) { seen += typeof p; p = times; }
  return seen + "|" + typeof p + p;
}
function each(n: number, items: number[]): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  for (const item of items) p = item;
  return typeof p + p;
}
function chosen(n: number, k: string): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  switch (k) {
    case "a": p = 1; break;
    case "b": p = "z"; break;
  }
  return typeof p + p;
}
function tried(n: number, text: string): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  try { p = JSON.parse(text).a as number; } catch { p = -1; }
  return typeof p + p;
}
function absent(v: number | undefined, c: boolean): string {
  let x = v;
  if (x === undefined) return "early";
  if (c) x = undefined;
  return x === undefined ? "gone" : "kept" + (x + 1);
}
function deep(n: number, a: boolean, b: boolean): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  if (a) { if (b) { p = 9; } else { return "out"; } }
  return typeof p + p;
}
console.log(branch(1, true), branch(1, false), branch(3, true));
console.log(both(3, true), both(3, false), both(1, false), both(9, true));
console.log(loop(1, 2), loop(1, 0), each(1, [4, 5]), each(1, []));
console.log(chosen(1, "a"), chosen(1, "b"), chosen(1, "c"), tried(1, '{"a":4}'), tried(1, "{"));
console.log(absent(1, true), absent(1, false), absent(undefined, true));
console.log(deep(1, true, true), deep(1, true, false), deep(1, false, true));
function keeps(v: number | undefined, times: number): number {
  if (v === undefined) return -1;
  while (times-- > 0) v = v * 2;
  if (v > 5) v = v + 0.5; else v += 1;
  do { v++; } while (v < 3);
  for (let i = 0; i < 2; i++) v -= i;
  return v.toFixed(1).length + v;
}
function shadowed(n: number, c: boolean): number {
  const p: string | number = pick(n);
  if (typeof p !== "string") return -1;
  if (c) { let p: string | number = 3; p = 4; if (p !== 4) return -2; }
  for (let p = 0; p < 2; p++) { if (p > 5) return -3; }
  return p.length;
}
function kept(n: number, c: boolean): number {
  let p: string | number = pick(n);
  if (typeof p !== "string") return -1;
  const reset = (): void => { p = "abc"; };
  if (c) reset();
  if (!c) p = p + "!";
  return p.length;
}
function around(n: number): string {
  let p: string | number = pick(n);
  if (typeof p !== "string") return "early";
  let seen = "";
  outer: for (const step of [1, 2, 3]) {
    if (typeof p === "number") { seen += p.toFixed(0); if (step === 3) break outer; } else { seen += p.length; }
    p = step * 10;
  }
  do { seen += typeof p; p = "end"; } while (seen.length < 12);
  return seen + p;
}
console.log(keeps(1, 2), keeps(undefined, 1), keeps(9, 0), shadowed(1, true), shadowed(1, false), kept(1, true), kept(1, false), around(1));
function unsafe(key: PropertyKey): boolean { return key === "__proto__"; }
function read(object: any, path: PropertyKey | readonly PropertyKey[], other?: any): any {
  switch (typeof path) {
    case "string": return "s" + path;
    case "number": return "n" + path;
    default: {
      if (Array.isArray(path)) return "list" + path.length;
      if (Object.is((path as any)?.valueOf(), -0)) { path = "-0"; } else { path = String(path); }
      if (unsafe(path)) return other;
      return object[path];
    }
  }
}
console.log(read({ "Symbol(q)": 5 }, Symbol("q")), read({}, ["a", 1]), read({}, "k"), read({}, 3));
