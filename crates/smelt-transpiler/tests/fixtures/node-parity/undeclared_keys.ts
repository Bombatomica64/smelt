// An object keeps the keys its type does not declare: where it is returned, compared, given to a wider name or held by a union.
type Pair = { n: number | undefined; s: string | undefined };
type In = { type: "a"; n: number } | { type: "b"; s: string } | { type: "c" };
function run<T, R>(value: T, handler: (x: T) => R): R {
  return handler(value);
}
const f = (input: In) => {
  if (input.type === "c") {
    return run(input, () => "other");
  }
  const pair: Pair = {
    n: input.type === "a" ? input.n : undefined,
    s: input.type === "b" ? input.s : undefined,
  };
  if (input.type === "a" && input.n === 0) {
    return run(pair.n, (x) => {
      return x;
    });
  }
  return run(pair, (x) => {
    return x;
  });
};
for (const i of [
  { type: "a", n: 20 },
  { type: "a", n: 0 },
  { type: "b", s: "str" },
  { type: "c" },
] as In[]) {
  const got = f(i);
  console.log(
    JSON.stringify(got),
    typeof got,
    typeof got === "object" ? Object.keys(got).join() : "-",
  );
}
function show(value: unknown): string {
  return value !== null && typeof value === "object"
    ? Object.keys(value).join() + JSON.stringify(value)
    : String(value);
}
console.log(show({ a: undefined, s: "str" }), show(f({ type: "b", s: "str" })));
const wide = { a: undefined, s: "str" };
const narrow: { s: string } = wide;
console.log(Object.keys(narrow).join(), "a" in narrow, show(narrow));
function same(a: unknown, b: unknown): boolean {
  return show(a) === show(b);
}
console.log(
  same({ a: undefined, s: "str" }, narrow),
  same({ s: "str" }, narrow),
);
type Other = { k: string };
const both: Pair | Other = { n: 1, s: undefined, k: "x" };
console.log(
  Object.keys(both).join(),
  "k" in both ? both.k : "-",
  JSON.stringify(both),
);
const list: (Pair | Other)[] = [{ k: "y", n: 2, s: "z" }, { k: "only" }];
list.forEach((item) => {
  console.log(Object.keys(item).join(), JSON.stringify(item));
});
