// A branch whose condition Smelt decides from the types or a literal is not
// lowered. The condition still runs, and what the dead branch declares stays.
let ticks = 0;
function tick(): number {
  ticks += 1;
  return ticks;
}
class Box {}
function box(): Box {
  ticks += 10;
  return new Box();
}

function describe(n: number, label: string): string {
  let out = "";
  if (typeof tick() === "string") {
    out += "dead";
  }
  if (typeof n === "object") {
    var seen = String(n);
    out += "never " + seen;
  } else {
    out += "number";
  }
  seen = "after";
  const picked = typeof n === "string" ? String(n).length : n + 1;
  const both = typeof n === "boolean" && String(n) === "x";
  const either = typeof label === "string" || String(n) === "x";
  if (false) {
    out += "literal";
  }
  return [out, seen, picked, both, either, ticks].join(" ");
}

console.log(describe(4, "a"));
console.log(describe(5, "b"));
const folded = [typeof tick() === "string", Array.isArray(tick()), box() instanceof Box, typeof tick() !== "undefined"];
console.log(folded.join(" "), ticks);

function kind(v: number | string): string {
  switch (typeof v) {
    case "number":
      if (typeof v === "string") {
        return "dead " + String(v);
      }
      return "number " + v;
    default:
      return "string " + v;
  }
}
console.log(kind(1), kind("a"));
