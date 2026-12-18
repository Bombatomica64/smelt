// Checker types that TypeScript computes but no annotation spells keep their
// most precise Rust type when Smelt re-spells them (`checker_types.rs`,
// `Respeller`) or lowers the same operator written in source.
//
// - `NoInfer<T>` only stops inference at the position it is written at; its
//   values are exactly `T`'s. Written in source it used to be an unknown
//   reference that erased `T` everywhere in the signature: `keep` was
//   `fn(SmeltList<SmeltUnknown>, SmeltUnknown) -> SmeltUnknown`. It is now
//   generic in `T`, and the checker's own `NoInfer<..>` types (which the
//   model saw as an opaque operator) carry their `T`.
// - A template literal type (`item_${number}`) and an intrinsic string
//   mapping (`Uppercase<S>`) are subsets of the strings; Rust's type for them
//   is the string. An unannotated literal holding one is now the record struct
//   of its checker type instead of a map of erased values.
// - Explicit type arguments type the arguments too: `keep<number>([], 9)`
//   passes the `number[]` it instantiates, where the empty `[]` used to be a
//   list of erased values that took `T` with it.
//
// Every line below is what Node prints; the generated program must match it.

function keep<T>(items: T[], fallback: NoInfer<T>): T {
  return items.length > 0 ? items[0] : fallback;
}

function apply<T>(value: T, render: (item: NoInfer<T>) => string): string {
  return render(value);
}

function tag(n: number) {
  return `item_${n}` as `item_${number}`;
}

function shout<S extends string>(text: S) {
  return text.toUpperCase() as Uppercase<S>;
}

function tally(words: string[]) {
  const counts: { [word: string]: number } = {};
  for (const word of words) {
    counts[word] = (counts[word] ?? 0) + 1;
  }
  return counts;
}

function run(): void {
  console.log(keep([3, 4], 9), keep<number>([], 9), keep(["a"], "z"));
  console.log(apply(41, (item) => (item + 1).toFixed(1)));

  const labelled = { label: tag(7), loud: shout("hi"), size: 2 };
  labelled.size += 1;
  console.log(labelled.label, labelled.loud, labelled.size);

  const counts = tally(["x", "y", "x"]);
  counts["z"] = 0;
  console.log(counts["x"], counts["y"], counts["z"], Object.keys(counts).join(","));
}

run();
