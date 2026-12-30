// Operations that keep a missing value where a number is required, instead of computing with it.
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
const miss = {} as { n: number };
const seen = (label: string, keep: () => unknown) => {
  try { console.log(label, keep()); } catch (error) { console.log(label, (error as Error).name); }
};
seen("promise", () => { Promise.resolve(get(miss, "n")); return "kept"; });
seen("map key", () => new Map<number, string>().set(get(miss, "n"), "x").size);
seen("set", () => new Set<number>().add(get(miss, "n")).size);
seen("list with", () => [1, 2].with(0, get(miss, "n")).length);
seen("fill", () => [1, 2].fill(get(miss, "n")).length);
