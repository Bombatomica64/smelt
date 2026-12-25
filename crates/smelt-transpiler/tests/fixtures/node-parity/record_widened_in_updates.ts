// A record widened by a call inside an update of one of its own entries.
type Wide = Record<string, string | number>;
const seen: Wide[] = [];
const f = (x: Wide): string => { seen.push(x); x["n"] = seen.length; return "!"; };
const own: Record<string, string> = { k: "a" };
own["k"] += f(own);
console.log(own["k"], seen[0]!["k"], JSON.stringify(own), JSON.stringify(seen[0]));
own["k"] += f(own);
console.log(own["k"], seen[0]!["k"], seen[1] === seen[0]);
const other: Record<string, string> = {};
other["k"] ??= f(other);
console.log(other["k"], JSON.stringify(other), JSON.stringify(seen[2]));
other["k"] ??= f(other);
other["m"] ||= f(other);
console.log(JSON.stringify(other), seen.length);
const g = (x: Wide): number => { x["w"] = "w"; return 2; };
const counts: Record<string, number> = { c: 1 };
counts["c"] += g(counts);
counts["c"]++;
console.log(counts["c"], JSON.stringify(counts));
const more: Record<string, number> = { c: 3 };
more["c"] = g(more) + more["c"]!;
more["c"] *= g(more);
more["d"] = (more["d"] ?? 0) + g(more);
console.log(JSON.stringify(more));
type WideLists = Record<string, number[] | string>;
const h = (x: WideLists): number => { x["t"] = "t"; return 7; };
const lists: Record<string, number[]> = {};
(lists["a"] ??= []).push(h(lists));
(lists["a"] ??= []).push(h(lists));
console.log(JSON.stringify(lists));
function local(): string {
  const r: Record<string, string> = { k: "x" };
  r["k"] += f(r);
  r["k"] = r["k"] + f(r);
  return JSON.stringify(r);
}
console.log(local());
class Held { data: Record<string, string> = { k: "h" }; run(): string { this.data["k"] += f(this.data); return JSON.stringify(this.data); } }
console.log(new Held().run());
export {};
