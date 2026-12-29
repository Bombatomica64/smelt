// A list or a set found in an optional union is spread as what it is.
export {};
function told(value: number[] | string | undefined, other: number): string {
  return value === undefined ? "undefined" : typeof value === "string" ? "text " + value : "list " + String([...value, other]);
}
function copied(v: number[] | string | undefined): number { if (typeof v === "object") { const c = [...v]; c.push(1); return c.length + v.length; } return -1; }
function added(...n: number[]): number { let t = 0; for (const x of n) t += x; return t; }
function handed(v: number[] | string | undefined): number { return typeof v === "object" ? added(...v) + Math.max(...v) : -1; }
function walked(v: number[] | string | undefined): number { let t = 0; if (Array.isArray(v)) for (const x of v) t += x; return t; }
function many(v: Set<number> | string | undefined): number { if (v instanceof Set) { const c = [...v, 9]; return c.length; } return -1; }
for (const v of [[1, 4], "w", undefined]) console.log(told(v, 2), copied(v), handed(v), walked(v));
console.log(many(new Set([1, 2])), many("s"), many(undefined));
