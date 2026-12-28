// A dictionary of lists of functions is the caller's as well.
type Step = (x: number) => number;
class Table {
  each<T>(steps: Record<string, ((x: T) => T)[]>, x: T): T {
    steps["a"].push((value) => value);
    steps["b"] = [];
    return steps["a"][0](x);
  }
}
const steps: Record<string, Step[]> = { a: [(x) => x - 1] };
console.log(new Table().each(steps, 3), steps.a.length, Object.keys(steps).join());
function first<T>(steps: Record<string, ((x: T) => T)[]>, x: T): T { steps["a"].push((v) => v); return steps["a"][0](x); }
console.log(first(steps, 9), steps.a.length);
