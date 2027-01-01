// Keys that are numbers come first, whenever they are written.
interface Codes {
  name: string;
  "10": number;
  "2": string;
}
const codes: Codes = { name: "n", "10": 1, "2": "two" };
const a = [1].map((b) => ({ b, ...{ 1: "x" } }));
console.log(
  a,
  JSON.stringify(a),
  a.map((m) => Object.keys(m).join()),
);
const c = [1].map((b) => ({ b, ...codes }));
console.log(
  JSON.stringify(c),
  c.map((m) => Object.keys(m).join()),
);
const d = [1].map((b) => ({ ...codes, b }));
console.log(JSON.stringify(d));
const e = [1].map((b) => ({ b, codes }));
console.log(JSON.stringify(e));
function f() {
  const held = { z: 1, "3": "three", "1": "one" };
  return held;
}
console.log(JSON.stringify(f()), f(), Object.keys(f()).join());
const wide = [1].map((b) => ({
  b,
  ...{ "01": 1, "4294967294": 2, "4294967295": 3, "-1": 4, "1.5": 5 },
}));
console.log(
  JSON.stringify(wide),
  wide.map((m) => Object.keys(m).join()),
);
const big = [1].map((b) => ({ b, "4294967295": 3, "01": 2, "-1": 4 }));
console.log(JSON.stringify(big));
export {};
