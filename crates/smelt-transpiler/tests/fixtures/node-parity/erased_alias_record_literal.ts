// An options alias that intersects an object arm with a union of timing arms and
// a dictionary erases as a whole; a literal passed for it keeps its own record type.
type Gate = { readonly mode?: "end"; readonly gap?: never } | { readonly mode: "start" | "both"; readonly gap?: number };
type Options<Args extends any[], R> = {
  readonly reducer?: (acc: R | undefined, ...params: Args) => R;
} & Gate & Record<string, unknown>;

function collect<Args extends any[], R>(
  { reducer, mode = "end", gap = 0 }: Options<Args, R>,
  ...inputs: Args[]
): string {
  let acc: R | undefined;
  for (const input of inputs) {
    if (reducer !== undefined) acc = reducer(acc, ...input);
  }
  return `${mode}:${gap}:${JSON.stringify(acc)}`;
}

const append = (acc: readonly string[] | undefined, item: string): readonly string[] =>
  acc === undefined ? [item] : [...acc, item];
const add = (acc: number | undefined, a: number, b: number): number => (acc ?? 0) + a * b;

console.log(collect({ reducer: append, mode: "start", gap: 3 }, ["a"], ["b"], ["c"]));
console.log(collect({ reducer: add, mode: "both" }, [1, 2], [3, 4]));
console.log(collect({ mode: "start", gap: 1 }));
console.log(collect({}, [1], [2]));
