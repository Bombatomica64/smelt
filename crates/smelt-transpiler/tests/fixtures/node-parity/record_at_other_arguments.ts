// A generic record kept at other type arguments than it was made at, when one of its
// properties is a function over a type parameter, which no converting view reaches.
export {};
type Kind = "a" | "b" | "c";
interface Matcher<I, K extends Kind = Kind> { variadic?: true; kind: K; hit(x: I): boolean; }
type AnyMatcher = Matcher<any, any>;
const isMatcher = (x: unknown): x is Matcher<unknown, Kind> => typeof x === "object" && x !== null && "hit" in x;
function split(pattern: unknown[]): [number, string] {
  const some: AnyMatcher[] = [];
  let rest = 0;
  for (const i of pattern.keys()) {
    const sub = pattern[i];
    if (isMatcher(sub) && sub.variadic) { some.push(sub); } else { rest++; }
  }
  return [rest, some.length ? some[0].kind + some[0].hit(1) + some[0].hit(2) : "none"];
}
const m: Matcher<number, "a" | "c"> = { variadic: true, kind: "a", hit: (x) => x === 1 };
m.kind = "c";
console.log(split([1, m, "x"]), m.kind, split([]));
