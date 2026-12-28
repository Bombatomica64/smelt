// An empty object literal is a record of its own, whatever its slot is typed; an absent `{}` is no `{}`.
const e = {};
console.log(e, Object.keys(e).length, JSON.stringify(e));
const acc: { [k: string]: number } = {};
acc.x = 1;
console.log(acc);
const merged = Object.assign({}, { a: 1 }, { b: 2 });
console.log(merged.a + merged.b);
const spread = { ...{}, z: 1 };
console.log(spread.z);
const O: Object = 5;
console.log(O.toString(), O.valueOf());
const P: Object = { q: 1 };
console.log(JSON.stringify(P), P.hasOwnProperty("q"));
const maybe: {} | undefined = [1, 2][5];
console.log(maybe ?? "absent");
function obj(x: object): string {
  return Array.isArray(x) ? "array" : typeof x;
}
console.log(
  obj([]),
  obj({}),
  obj(() => 1),
  obj(new Date(0)),
);
