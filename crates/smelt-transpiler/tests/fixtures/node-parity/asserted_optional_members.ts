// A member read through an assertion on a value that may be nullish, and may
// hold anything there.
const values: unknown[] = [{ then: 5 }, {}, null, undefined, { then: null }, { then: undefined }, "text", [].map];
for (const next of values) {
  const callable = !!(next as { then?: Function })?.then;
  const seen = (next as { then?: Function })?.then;
  console.log(callable, seen === undefined, seen === null, seen == null, typeof seen);
}
const held: unknown = { then: (x: number): number => x + 1 };
const run = (held as { then?: Function })?.then;
console.log(typeof run, run === (held as { then?: Function }).then);
