// One generic function called with typed values and with values of type any or unknown.
function pair<A, B>(a: A, b: B) {
  return { a, b };
}
const loose: any = JSON.parse('{"deep":[1,2]}');
const un: unknown = "u";
const typed = pair(1, "t");
const erased = pair(loose, un);
const half = pair(loose.deep, 2);
console.log(typed.a + 1, erased.a.deep.length, erased.b, half.a[1], half.b * 2);
erased.a.deep.push(3);
console.log(
  JSON.stringify(loose),
  erased.a === loose,
  JSON.stringify([typed, erased, half]),
);
function through(x: any) {
  return pair(x, x).a;
}
console.log(through(3), through("s"));
export {};
