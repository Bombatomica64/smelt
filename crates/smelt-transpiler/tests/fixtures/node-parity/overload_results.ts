// An implementation that knows nothing of its overloads, as a helper that takes
// its data first or last has.
function dataFirstOrLast(run: (...given: any[]) => unknown, given: readonly unknown[]): unknown {
  return given.length === run.length ? run(...given) : (data: unknown) => run(data, ...given);
}

// The type parameter is its bound in every type of the signature.
type Average<T extends readonly number[]> =
  | (T extends readonly [] ? never : number)
  | (T extends readonly [unknown, ...unknown[]] ? never : undefined);

function average<T extends readonly number[]>(data: T): Average<T>;
function average(): <T extends readonly number[]>(data: T) => Average<T>;
function average(...given: readonly unknown[]): unknown {
  return dataFirstOrLast(averageOf, given);
}
function averageOf<T extends readonly number[]>(data: T): T[number] | undefined {
  if (data.length === 0) return undefined;
  let total = 0;
  for (const value of data) total += value;
  return total / data.length;
}

console.log(average([1, 2, 6]), average([4]) === 4, average([]) === undefined);
console.log(average()([2, 4]));

// The function that is returned takes the type the callbacks take.
function passes<T>(data: T, tests: readonly ((data: T) => boolean)[]): boolean;
function passes<T>(tests: readonly ((data: T) => boolean)[]): (data: T) => boolean;
function passes(...given: readonly unknown[]): unknown {
  return dataFirstOrLast(passesAll, given);
}
const passesAll = <T>(data: T, tests: readonly ((data: T) => boolean)[]): boolean =>
  tests.every((test) => test(data));

type Crate = { label: string; weight: number };
const byNumber = [(value: number) => value % 3 === 0, (value: number) => value > 3] as const;
const byCrate = [(crate: Crate) => crate.weight > 1, (crate: Crate) => crate.label !== ""] as const;
const light: Crate = { label: "light", weight: 1 };
const isHeavy = passes(byCrate);
console.log(passes(12, byNumber), passes(byNumber)(12), passes(byNumber)(3));
console.log(isHeavy(light), isHeavy({ label: "heavy", weight: 2 }), passes(light, byCrate));

// `Fallback` is what a function that answers nothing gives.
type Case<T, R> = readonly [when: (data: T) => boolean, then: (data: T) => R];
function choose<T, R, Fallback = never>(
  data: T,
  first: Case<T, R>,
  fallback?: (data: T) => Fallback,
): R | Fallback;
function choose<T, R, Fallback = never>(
  first: Case<T, R>,
  fallback?: (data: T) => Fallback,
): (data: T) => R | Fallback;
function choose(...given: any[]): unknown {
  const [data, [when, then], fallback] = given;
  return when(data) ? then(data) : fallback?.(data);
}
const always = <const T>(value: T): (<Args extends readonly unknown[]>(...args: Args) => T) => () => value;

function describe(weight: number): string | undefined {
  const text = choose(weight, [always(weight > 1), always("heavy")], always(undefined));
  return text;
}
console.log(describe(2), describe(0));

// Nothing declares the element type of the result, so a body per call would
// give back what the one body does.
function level<T, D extends number = 1>(items: readonly T[], depth = 1 as D): Array<FlatArray<T[], D>> {
  const result: Array<FlatArray<T[], D>> = [];
  const add = (parts: readonly T[], left: number) => {
    for (const part of parts) {
      if (Array.isArray(part) && left > 0) {
        add(part, left - 1);
      } else {
        result.push(part as FlatArray<T[], D>);
      }
    }
  };
  add(items, depth);
  return result;
}
function spread<T, U, D extends number = 1>(
  items: readonly T[],
  each: (item: T, index: number) => U,
  depth: D = 1 as D,
): Array<FlatArray<U[], D>> {
  return level(
    items.map((item, index) => each(item, index)),
    depth,
  );
}
console.log(JSON.stringify(spread([1, 2], (n) => [n, n * 10])), JSON.stringify(spread(["a"], (text) => [[text]], 2)));
// The condition holds, and what it answers is a name of the library alone: the
// value may still be absent.
type Only<T> = T extends unknown ? FlatArray<T[], 0> : never;
function only<T extends object>(data: T, keep: (data: T) => boolean): Only<T>;
function only<T extends object>(keep: (data: T) => boolean): (data: T) => Only<T>;
function only(...given: readonly unknown[]): unknown {
  return dataFirstOrLast(onlyIf, given);
}
const onlyIf = (data: object, keep: (data: object) => boolean): object | undefined => (keep(data) ? data : undefined);
const sign = Symbol("sign");
console.log(JSON.stringify(only({ [sign]: 1 }, () => false)), JSON.stringify(only({ [sign]: 1 }, () => true)));
