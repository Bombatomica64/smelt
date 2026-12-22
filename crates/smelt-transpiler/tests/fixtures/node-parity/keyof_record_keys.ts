type Mode = "dark" | "light";
interface Settings { mode: Mode; size: number; note?: string; limit: number | null; id: string | number; onChange?: (n: number) => void; both?: string | null; tags: string[] }
const s: Settings = { mode: "dark", size: 1, limit: null, id: 7, tags: ["a"] };
function put<K extends keyof Settings>(target: Settings, key: K, value: Settings[K]): void { target[key] = value; }
function read<K extends keyof Settings>(key: K): Settings[K] { return s[key]; }
put(s, "mode", "light"); put(s, "size", 2); put(s, "note", "hi"); put(s, "limit", 5); put(s, "id", "x");
let heard = 0;
put(s, "onChange", (n) => { heard += n; });
s.onChange?.(3);
console.log(heard, s.mode, s.size, s.note, s.limit, s.id);
put(s, "note", undefined); put(s, "limit", null); put(s, "both", null);
console.log(s.note, s.limit, s.both, read("both"), read("limit"), read("note"));
const limit = read("limit");
console.log(limit === null, typeof read("size"), read("tags").length);
put(s, "tags", ["p", "q"]);
read("tags").push("r");
console.log(s.tags, read("size") + 1);
for (const key of ["mode", "size", "limit", "both"] as (keyof Settings)[]) { const v = s[key]; if (typeof v !== "function") console.log(key, v); }
function local(): string {
  const seen: string[] = [];
  function change<K extends "size" | "limit">(key: K, value: number): void { s[key] = value; seen.push(key); }
  const show = <K extends Mode>(m: K): K => m;
  change("size", 40); change("limit", 41);
  return seen.join() + show("dark") + s.size + s.limit;
}
console.log(local());
enum Level { Low = "low", High = "high" }
const same = <L extends Level>(l: L): L => l;
function num<N extends 1 | 2 | 3>(n: N): number { return n * 2; }
console.log(same(Level.High), num(3));
function patch(target: Settings, change: Partial<Settings>): void {
  for (const key in change) { const k = key as keyof Settings; put(target, k, change[k] as Settings[typeof k]); }
}
patch(s, { size: 99, note: "patched" });
console.log(s.size, s.note);
function some(key: "size" | "limit"): number | null { return s[key]; }
console.log(some("size"), some("limit"));
function plus(key: "size"): number { return s[key] + 1; }
console.log(plus("size"));
function maybe(o: Settings | undefined, key: keyof Settings): unknown { return o?.[key]; }
console.log(maybe(s, "size"), maybe(undefined, "size"));
interface Hooks { a: (n: number) => number; b: (n: number) => number }
const hooks: Hooks = { a: (n) => n + 1, b: (n) => n + 2 };
function run(name: keyof Hooks, n: number): number { return hooks[name](n); }
console.log(run("a", 1), run("b", 1));
class Pair { left = 1; right = "r"; get sum(): string { return this.left + this.right; } }
const at = <K extends keyof Pair>(p: Pair, k: K): Pair[K] => p[k];
const pair = new Pair();
console.log(at(pair, "left") + 1, at(pair, "right"), at(pair, "sum"));
