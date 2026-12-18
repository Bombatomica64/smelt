let t = 0;
function tick(): number {
  t++;
  console.log("tick", t);
  return t * 10;
}
function str(): string {
  console.log("str");
  return "s" + t;
}
export const n = tick();
export const s = str();
export const o = { v: tick() };
export const xs = [tick()];
console.log("effects body", t);
const late = tick();
export { late as viaSpecifier };
console.log("after specifier", t);
