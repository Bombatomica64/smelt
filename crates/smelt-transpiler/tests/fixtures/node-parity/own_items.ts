function same<T>(value: T): T {
  return value;
}
function pairs<A, B>(left: A[], right: B): [A, B][] {
  return left.map((item) => [item, right]);
}
const keep: <V>(value: V) => V = same;
const joined: <X, Y>(left: X[], right: Y) => [X, Y][] = pairs;
const both = [same, keep];
const list = [1, 2];
console.log(keep(3), keep("x"), keep(list) === list);
console.log(joined(list, "r"));
console.log(both.length, both[0] === both[1], both[1]("y"));
export {};
