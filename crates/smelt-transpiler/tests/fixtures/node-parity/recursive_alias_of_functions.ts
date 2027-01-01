type GenericEvolver = { [P in string]: GenericEvolver | ((data: unknown) => unknown) };
function walk(data: unknown, evolver: GenericEvolver): unknown {
  if (typeof data !== "object" || data === null) return data;
  const out = { ...data } as Record<string, unknown>;
  for (const [key, value] of Object.entries(evolver)) {
    if (key in out) out[key] = typeof value === "function" ? value(out[key]) : walk(out[key], value);
  }
  return out;
}
console.log(walk({ a: 1, b: { c: "x", d: 2 } }, { a: (v) => (v as number) + 1, b: { c: (v) => (v as string) + "!" }, z: {} }));
