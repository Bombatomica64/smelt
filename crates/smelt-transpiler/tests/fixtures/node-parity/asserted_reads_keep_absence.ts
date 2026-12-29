// An assertion changes the static type, never the value: a missing value read
// under one is still missing when it is tested, compared or passed on, and only
// its first use as a present value throws.
class P { name: string; constructor(name: string) { this.name = name; } }
function run(name: string, f: () => unknown): void {
  let text: string;
  try { text = String(f()); } catch (e) { text = "threw " + (e instanceof TypeError) + " " + (e as Error).message; }
  console.log(name + ": " + text);
}
const none: P[] = [];
const one: P[] = [new P("a")];
const words: string[][] = [];
const names: string[] = ["x"];
const nums: number[] = [0];
const fns: (() => string)[] = [];
const byKey: Record<string, P> = {};
const map = new Map<string, P>();
const takesOptional = (p?: P): string => (p ? p.name : "none");
const takes = (p: P): string => (p ? p.name : "none");
// An element read with `!`.
run("bang if", () => { if (none[0]!) return "some"; return "none"; });
run("bang not", () => { return !none[0]!; });
run("bang or", () => ((none[0]! || new P("d")).name));
run("bang nullish", () => ((none[0]! ?? new P("d")).name));
run("bang undef", () => (none[0]! === undefined));
run("bang typeof", () => (typeof none[0]!));
run("bang read", () => (none[0]!.name));
run("bang local if", () => { const p = none[0]!; if (!p) return "none"; return p.name; });
run("bang local use", () => { const p = none[0]!; return p.name; });
run("bang local eq", () => { const p = none[0]!; return p === undefined; });
run("bang local chain", () => { const p = none[0]!; return p?.name; });
run("bang typed local", () => { const p: P = none[0]!; return p ? "some" : "none"; });
run("bang assigned", () => { let p: P = new P("q"); p = none[0]!; return p ? "some" : "none"; });
run("bang closure test", () => { const p = none[0]!; const f = () => (p ? "some" : "none"); return f(); });
run("bang pass", () => (takes(none[0]!)));
run("bang pass optional", () => (takesOptional(none[0]!)));
run("bang text", () => (String(none[0]! === one[0])));
// An element read with `as P`.
run("as if", () => { if ((none[0] as P)) return "some"; return "none"; });
run("as not", () => { return !(none[0] as P); });
run("as or", () => (((none[0] as P) || new P("d")).name));
run("as nullish", () => (((none[0] as P) ?? new P("d")).name));
run("as undef", () => ((none[0] as P) === undefined));
run("as typeof", () => (typeof (none[0] as P)));
run("as read", () => ((none[0] as P).name));
run("as local if", () => { const p = (none[0] as P); if (!p) return "none"; return p.name; });
run("as local use", () => { const p = (none[0] as P); return p.name; });
run("as local eq", () => { const p = (none[0] as P); return p === undefined; });
run("as assigned", () => { let p: P = new P("q"); p = (none[0] as P); return p ? "some" : "none"; });
run("as closure test", () => { const p = (none[0] as P); const f = () => (p ? "some" : "none"); return f(); });
run("as pass", () => (takes((none[0] as P))));
run("as text", () => (String((none[0] as P) === one[0])));
// A `Map` entry.
run("get if", () => { if (map.get("k")!) return "some"; return "none"; });
run("get not", () => { return !map.get("k")!; });
run("get or", () => ((map.get("k")! || new P("d")).name));
run("get nullish", () => ((map.get("k")! ?? new P("d")).name));
run("get undef", () => (map.get("k")! === undefined));
run("get typeof", () => (typeof map.get("k")!));
run("get read", () => (map.get("k")!.name));
run("get local if", () => { const p = map.get("k")!; if (!p) return "none"; return p.name; });
run("get local use", () => { const p = map.get("k")!; return p.name; });
run("get local eq", () => { const p = map.get("k")!; return p === undefined; });
run("get assigned", () => { let p: P = new P("q"); p = map.get("k")!; return p ? "some" : "none"; });
run("get closure test", () => { const p = map.get("k")!; const f = () => (p ? "some" : "none"); return f(); });
run("get pass", () => (takes(map.get("k")!)));
run("get text", () => (String(map.get("k")! === one[0])));
// A record's key.
run("rec if", () => { if (byKey["k"]!) return "some"; return "none"; });
run("rec not", () => { return !byKey["k"]!; });
run("rec or", () => ((byKey["k"]! || new P("d")).name));
run("rec nullish", () => ((byKey["k"]! ?? new P("d")).name));
run("rec undef", () => (byKey["k"]! === undefined));
run("rec typeof", () => (typeof byKey["k"]!));
run("rec read", () => (byKey["k"]!.name));
run("rec local if", () => { const p = byKey["k"]!; if (!p) return "none"; return p.name; });
run("rec local use", () => { const p = byKey["k"]!; return p.name; });
run("rec local eq", () => { const p = byKey["k"]!; return p === undefined; });
run("rec assigned", () => { let p: P = new P("q"); p = byKey["k"]!; return p ? "some" : "none"; });
run("rec closure test", () => { const p = byKey["k"]!; const f = () => (p ? "some" : "none"); return f(); });
run("rec pass", () => (takes(byKey["k"]!)));
run("rec text", () => (String(byKey["k"]! === one[0])));
// The answer of `find`.
run("find if", () => { if (none.find((p) => p.name === "z")!) return "some"; return "none"; });
run("find not", () => { return !none.find((p) => p.name === "z")!; });
run("find or", () => ((none.find((p) => p.name === "z")! || new P("d")).name));
run("find nullish", () => ((none.find((p) => p.name === "z")! ?? new P("d")).name));
run("find undef", () => (none.find((p) => p.name === "z")! === undefined));
run("find typeof", () => (typeof none.find((p) => p.name === "z")!));
run("find read", () => (none.find((p) => p.name === "z")!.name));
run("find local if", () => { const p = none.find((p) => p.name === "z")!; if (!p) return "none"; return p.name; });
run("find local use", () => { const p = none.find((p) => p.name === "z")!; return p.name; });
run("find local eq", () => { const p = none.find((p) => p.name === "z")!; return p === undefined; });
run("find assigned", () => { let p: P = new P("q"); p = none.find((p) => p.name === "z")!; return p ? "some" : "none"; });
run("find closure test", () => { const p = none.find((p) => p.name === "z")!; const f = () => (p ? "some" : "none"); return f(); });
run("find pass", () => (takes(none.find((p) => p.name === "z")!)));
run("find text", () => (String(none.find((p) => p.name === "z")! === one[0])));
// The answer of `pop`.
run("pop if", () => { if (none.pop()!) return "some"; return "none"; });
run("pop not", () => { return !none.pop()!; });
run("pop or", () => ((none.pop()! || new P("d")).name));
run("pop nullish", () => ((none.pop()! ?? new P("d")).name));
run("pop undef", () => (none.pop()! === undefined));
run("pop typeof", () => (typeof none.pop()!));
run("pop read", () => (none.pop()!.name));
run("pop local if", () => { const p = none.pop()!; if (!p) return "none"; return p.name; });
run("pop local use", () => { const p = none.pop()!; return p.name; });
run("pop local eq", () => { const p = none.pop()!; return p === undefined; });
run("pop assigned", () => { let p: P = new P("q"); p = none.pop()!; return p ? "some" : "none"; });
run("pop closure test", () => { const p = none.pop()!; const f = () => (p ? "some" : "none"); return f(); });
run("pop pass", () => (takes(none.pop()!)));
run("pop text", () => (String(none.pop()! === one[0])));
// Other types, loops and `let p!: P`.
run("present if", () => { if (one[0]!) return "some"; return "none"; });
run("present or", () => ((one[0]! || new P("d")).name));
run("present undef", () => (one[0]! === undefined));
run("present local if", () => { const p = one[0]!; if (!p) return "none"; return p.name; });
run("list local", () => { const r = words[0]!; if (!r) return "none"; return r.join(); });
run("list use", () => words[0]!.length);
run("fn", () => fns[0]!());
run("fn local", () => { const f = fns[0]!; return f ? f() : "none"; });
run("string eq", () => names[3]! === undefined);
run("string local eq", () => { const s = names[3]!; return s === undefined; });
run("string local if", () => { const s = names[3]!; return s ? "some" : "none"; });
run("string typeof", () => typeof names[3]!);
run("number eq", () => nums[3]! === undefined);
run("number local eq", () => { const n = nums[3]!; return n === undefined; });
run("number sum", () => nums[3]! + 1);
run("number zero", () => { const n = nums[0]!; return n === undefined; });
run("write", () => { none[0]!.name = "w"; return "wrote"; });
run("while", () => { const s = [new P("x"), new P("y")]; let n = 0; let top = s.length - 1; while (s[top]!) { n++; top--; if (n > 9) break; } return n; });
run("while pop", () => { const s = [new P("x"), new P("y")]; let n = 0; let p = s.pop()!; while (p) { n++; p = s.pop()!; if (n > 9) break; } return n; });
run("definite", () => { let p!: P; const set = (b: boolean) => { if (b) p = new P("s"); }; set(false); if (!p) return "none"; return p.name; });
run("definite use", () => { let p!: P; const set = (b: boolean) => { if (b) p = new P("s"); }; set(false); return p.name; });
run("definite set", () => { let p!: P; const set = (b: boolean) => { if (b) p = new P("s"); }; set(true); if (!p) return "none"; return p.name; });
run("definite string", () => { let p!: string; const set = (b: boolean) => { if (b) p = "s"; }; set(false); return p === undefined; });
// The condition's outcome is known, and its calls and getters still run.
const log: string[] = [];
class Noisy {
  get part(): P {
    log.push("getter");
    return new P("n");
  }
  make(): P {
    log.push("call");
    return new P("n");
  }
}
run("effects", () => {
  const noisy = new Noisy();
  const first = noisy.make()! ? "yes" : "no";
  if (!noisy.part!) log.push("missing");
  while (!noisy.make()) log.push("again");
  return first + log.join();
});
// An element used at once is one checked read, and holds no `Option`.
function initials(parts: P[], i: number): number {
  const part = parts[i]!;
  return part.name.length * part.name.length;
}
run("used at once", () => initials(one, 0));
run("used at once, absent", () => initials(none, 0));
// A tested element holds one.
function described(parts: P[], i: number): string {
  const part = parts[i]!;
  return part ? part.name : "none";
}
run("described", () => described(one, 0) + described(none, 0));
// Two reads of one checked record need one check, and neither can fail after it.
function either(records: Record<string, P>[], i: number): string {
  const record = records[i]!;
  const found = record["x"] || record["all"];
  return found ? found.name : "none";
}
const records: Record<string, P>[] = [{ all: new P("a"), x: new P("x") }, { all: new P("a") }];
run("either", () => either(records, 0) + either(records, 1));
run("either, absent", () => either(records, 2));
// A default takes the place of a missing element in the read itself.
function defaulted(parts: P[], i: number, other: P): string {
  const part = parts[i] ?? other;
  return part.name;
}
run("defaulted", () => defaulted(one, 0, new P("o")) + defaulted(none, 0, new P("o")));
// Whether a list reaches a place is a question of its length.
function several(parts: P[]): boolean {
  if (parts[1]) return true;
  return false;
}
run("several", () => several([new P("a"), new P("b")]));
run("not several", () => several(one) || several(none));
// Two reads that may be absent are the same object, or both absent.
interface Point { x: number; label?: string }
const a: Point = { x: 1 };
const b: Point = { x: 1 };
const points: Point[] = [a, b, a];
const byName = new Map<string, Point>([["a", a], ["b", b]]);
const lists: number[][] = [[1], [1]];
const twins = [new P("t"), new P("t")];
run("same record", () => [points[0] === points[1], points[0] === points[2], points[0] !== points[1], points[5] === points[6], points[0] === points[6]].join());
run("same entry", () => [byName.get("a") === byName.get("b"), byName.get("a") === byName.get("a"), byName.get("a") === a, byName.get("z") === byName.get("y")].join());
run("same list", () => [lists[0] === lists[1], lists[1] === lists[1]].join());
run("same instance", () => [twins[0] === twins[1], twins[0] === twins[0], twins[0] == twins[1]].join());
function sameOrNull(left: Point | null | undefined, right: Point | null | undefined): boolean {
  return left === right;
}
run("same nullish", () => [sameOrNull(a, b), sameOrNull(a, a), sameOrNull(null, undefined), sameOrNull(null, null)].join());

// Taken more than once, the value goes into a variable that outlives the read.
function lastTaken<T>(v: T | null, first: T): T {
  let kept = first;
  for (let i = 0; i < 2; i++) {
    kept = v!;
  }
  return kept;
}
function takenByClosure<T>(v: T | null, first: T): T {
  let kept = first;
  const take = () => {
    kept = v!;
  };
  take();
  return kept;
}
function filledIn<T>(v: T[] | null, item: T): T[] {
  let kept: T[] = [];
  for (let i = 0; i < 2; i++) {
    if (v === null) {
      v = [item];
    }
    kept = v;
  }
  return kept;
}
console.log(lastTaken<number | null>(null, 1), lastTaken<number | null>(3, 1));
console.log(takenByClosure<number | null>(null, 1), takenByClosure<number | null>(4, 1));
console.log(filledIn<number | null>(null, 1), filledIn<number | null>(null, null), filledIn<number | null>([5], 1));
