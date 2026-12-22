let u: number | string | undefined;
u = 5;
console.log(u.toFixed(1));
u = "x";
console.log(u.toUpperCase());
u = undefined;
console.log(u === undefined);

function describe(v: number | string[] | boolean | undefined): string {
  if (typeof v === "number") return v.toFixed(2);
  if (typeof v === "boolean") return v ? "yes" : "no";
  if (Array.isArray(v)) return v.join("+") + v.length + v[0];
  return "none";
}
console.log(describe(1.5), describe(["a", "b"]), describe(false), describe(undefined));

interface Point { x: number; y: number; }
let p: Point | string | null = null;
p = { x: 1, y: 2 };
console.log(p.x + p.y);
p = "far";
console.log(p.length);

let plain: number | string = 1;
plain = "two";
console.log(plain.padStart(5, "."));
plain = 3;
console.log(plain.toFixed(0));

// Near miss: two arms survive, so the value keeps its union.
function wide(w: number | string | boolean | undefined): string {
  if (w !== undefined && typeof w !== "boolean") return String(w) + "!";
  return "-";
}
console.log(wide(4), wide("s"), wide(true), wide(undefined));

// A builtin method on the narrowed arm mutates the caller's array.
function grow(v: number | number[] | undefined): string {
  if (Array.isArray(v)) { v[0] = 9; v[1] += 1; v.push(4); return v.join(",") + v.length; }
  return "n";
}
const shared = [1, 2];
console.log(grow(shared), shared.join(","), grow(3));
let s: number[] | string | undefined;
s = [3, 1, 2];
s.sort();
s.reverse();
console.log(s.pop(), s.shift(), s.join(), s.at(0), s.includes(1));
