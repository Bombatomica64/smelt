type Home = { street: string };
function same(all: Map<string, string>, pairs: [string, string][]): number {
  let n = 0;
  for (const [key, value] of pairs) {
    if (Object.is(all.get(key), value)) { n += 1; }
    if (Object.is(value, all.get(key))) { n += 10; }
    if (all.get(key) === value) { n += 100; }
  }
  return n;
}
console.log(same(new Map([["a", "1"], ["b", "2"]]), [["a", "1"], ["b", "3"], ["c", "1"]]));
function untyped(all: Map<string, unknown>, pairs: [string, unknown][]): number {
  let n = 0;
  for (const [key, value] of pairs) {
    if (all.get(key) === value) { n += 1; }
    if (Object.is(value, all.get(key))) { n += 10; }
  }
  return n;
}
const home: Home = { street: "s" };
console.log(untyped(new Map<string, unknown>([["a", home], ["b", NaN], ["d", undefined]]), [["a", home], ["b", NaN], ["c", undefined], ["d", undefined], ["a", { street: "s" }]]));
