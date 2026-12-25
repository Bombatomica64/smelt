// `o.v++` on a bigint: beside a number arm, beside text, and through another name.
interface Big { v: bigint | string }
function step(o: Big, k: Big): string {
  if (typeof o.v === "bigint") {
    k.v = "5";
    try { const old = o.v++; return "stored " + String(old); } catch (e) { return e instanceof TypeError ? "TypeError" : "other"; }
  }
  return "text";
}
function plain(o: Big): string {
  if (typeof o.v === "bigint") { const old = o.v++; return String(old) + " " + String(o.v); }
  return "text";
}
interface Mix { v: bigint | number }
function mix(o: Mix, k: Mix): string {
  if (typeof o.v === "bigint") { k.v = 4; const old = o.v++; return String(old) + " " + String(o.v); }
  return "number";
}
const m: Mix = { v: 1n };
console.log(mix(m, m));
console.log(mix({ v: 1n }, { v: 2n }));
console.log(plain({ v: 9n }));
console.log(step({ v: 9n }, { v: 1n }));
