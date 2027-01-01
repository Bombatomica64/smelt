// A generator or an iterable instance beside an array in `?:`, `??` and `||`
// stays what it is: it is not read until the program iterates it.
function* steps(): Generator<number, string, unknown> {
  console.log("start");
  yield 1;
  return "r";
}
class Countdown {
  constructor(private left: number) {}
  *[Symbol.iterator](): Generator<number, void, unknown> {
    console.log("iterating");
    while (this.left > 0) {
      yield this.left;
      this.left -= 1;
    }
  }
}
function maybe(given: boolean): number[] | undefined {
  return given ? [5] : undefined;
}
function show(label: string, isArray: boolean): void {
  console.log(label, isArray);
}
for (const given of [true, false]) {
  const a = given ? [7, 8] : steps();
  show("?: generator", Array.isArray(a));
  console.log([...a]);
  const b = given ? steps() : [7, 8];
  show("?: generator first", Array.isArray(b));
  console.log([...b]);
  const c = maybe(given) ?? steps();
  show("?? generator", Array.isArray(c));
  console.log([...c]);
  const d = maybe(given) || steps();
  show("|| generator", Array.isArray(d));
  console.log([...d]);
  const e = given ? [7] : new Countdown(2);
  show("?: instance", Array.isArray(e));
  console.log([...e]);
  const f = maybe(given) ?? new Countdown(2);
  show("?? instance", Array.isArray(f));
  console.log([...f]);
  const g = maybe(given) ?? (given ? [3] : steps());
  show("nested", Array.isArray(g));
  for (const item of g) console.log(item);
}
function* ends(given: boolean): Generator<number, void, unknown> {
  const done = yield* maybe(given) ?? steps();
  console.log("done", done);
}
console.log([...ends(true)], [...ends(false)]);
// A place that takes an `Iterable<T>` still takes either.
function total(items: Iterable<number>): number {
  let sum = 0;
  for (const item of items) sum += item;
  return sum;
}
console.log(total(maybe(false) ? [7, 8] : steps()), total(maybe(true) ?? steps()));
