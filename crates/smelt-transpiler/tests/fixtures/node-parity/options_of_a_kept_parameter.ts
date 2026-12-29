interface Options<R> {
  make?: (value: number) => R;
  first?: number;
  label?: string;
}
interface Shape<V> {
  widths: Record<string, string>;
  wide?: string;
  convert?: (text: string) => V;
}
function start<R>(value: number, fallback: (value: number) => R, options?: Options<R>): R {
  const first = options?.first ?? 1;
  const make = options?.make ?? fallback;
  return make(value + first);
}
function named<R>(value: number, fallback: (value: number) => R, options?: Options<R>): [string, R] {
  if (options === undefined) return ["none", start(value, fallback)];
  if (!options.make) return [options.label ?? "plain", start(value, fallback, options)];
  return [options.label ? options.label : "made", start(value, fallback, options)];
}
function reader<V>(shape: Shape<V>, otherwise: V): (text: string, width: string) => V {
  return (text, width) => {
    const found = shape.widths[width] ?? (shape.wide !== undefined ? shape.widths[shape.wide] : undefined);
    if (found === undefined || !text.startsWith(found)) return otherwise;
    return shape.convert !== undefined ? shape.convert(text) : otherwise;
  };
}
const calls: string[] = [];
const text = (value: number): string => {
  calls.push("text");
  return `<${value}>`;
};
type Held<V> = { of: V };
function lazily<T>(key: (item: T, all: readonly T[]) => Held<T>): (item: T, all: readonly T[]) => T | null {
  const erased = key as (...given: any[]) => Held<T>;
  const seen = new Set<Held<T>>();
  return (item, all) => {
    const made = erased(item, all);
    if (seen.has(made)) return null;
    seen.add(made);
    return item;
  };
}
function keyed<T, K>(item: T, key: (item: T) => K | undefined): string {
  const made = key(item);
  return made !== undefined ? "kept" : "none";
}
console.log(start(1, text), start(1, text, { first: 5 }), start(1, text, { make: (value) => `[${value}]` }));
console.log(start(1, (value) => ({ value }), { first: 3 }), start(2, (value) => value * 2));
console.log(named(1, text), named(1, text, { label: "l" }), named(1, text, { make: String, label: "" }));
console.log(calls.length);
const months = reader({ widths: { a: "x", b: "yy" }, wide: "b", convert: (value) => value.length }, -1);
console.log(months("xab", "a"), months("yya", "c"), months("zz", "a"));
console.log(reader({ widths: { a: "x" } }, "no")("x", "a"));
const kinds: Held<number>[] = [{ of: 0 }, { of: 1 }];
const once = lazily<number>((item) => kinds[item % 2]!);
console.log([1, 2, 3, 4].map((item, _, all) => String(once(item, all))).join());
console.log(keyed(1, (item) => item + 1), keyed("a", () => undefined), keyed("a", (): string | null => null));
