// A step reads the text another name stored as a number, which the declared type
// has no arm for.
interface Big { v: bigint | string }
function step(o: Big, k: Big): string {
  if (typeof o.v !== "bigint") { return "text"; }
  k.v = "5";
  try { const old = o.v++; return `${typeof old} ${typeof o.v}`; } catch (e) { return e instanceof TypeError ? "TypeError" : "other"; }
}
const shared: Big = { v: 9n };
console.log(step(shared, shared), typeof shared.v);
console.log(step({ v: 9n }, shared));
