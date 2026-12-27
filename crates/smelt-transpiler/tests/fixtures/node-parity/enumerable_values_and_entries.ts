// `Object.values` and `Object.entries` answer for the properties `Object.keys` lists.
class Fail extends RangeError {
  code = 7;
}
const f = new Fail("typed");
console.log(Object.values(f).join(), Object.entries(f).join("|"), Object.keys(f).join());
const g: any = f;
console.log(Object.values(g).join(), Object.entries(g).join("|"), Object.keys(g).join());
const odd: any[] = [
  new Date(0),
  /a/g,
  new Map([[1, 2]]),
  new Set([1]),
  [7, 8],
  "ab",
  new Uint8Array([3, 4]),
  () => 1,
  { z: 1 },
  Object.create({ up: 1 }),
];
for (const o of odd)
  console.log(Object.keys(o).join(), "|", Object.values(o).join(), "|", Object.entries(o).join(";"));
const rec: Record<string, any> = g;
console.log(Object.values(rec).join(), Object.entries(rec).join("|"));
