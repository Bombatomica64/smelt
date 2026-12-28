// The entries of an untyped object, read as a dictionary whose values may be absent.
export {};
const parsed = (text: string): any => JSON.parse(text);
const run = (name: string, body: () => unknown): void => {
  try {
    console.log(name, body());
  } catch (error) {
    console.log(name, (error as Error).name);
  }
};
const values = (d: Record<string, number | null>): unknown => Object.values(d);
const read = (d: Record<string, string | null>): unknown => [d["a"], d["b"], d["c"]];
const lists = (d: Record<string, (number | null)[]>): unknown => d["a"];
const either = (d: Record<string, number | string | null>): unknown => Object.entries(d);
const gaps = (d: Record<string, number | undefined>): unknown => Object.values(d);
const lengths = (d: Record<string, string>): number => {
  let sum = 0;
  for (const key in d) {
    sum += d[key]!.length;
  }
  return sum;
};
const flags = (d: Record<string, boolean>): number => Object.values(d).filter((on) => on).length;
const holed: any = { a: 1 };
holed.b = undefined;
run("values", () => values(parsed('{"a":1,"b":null}')));
run("read", () => read(parsed('{"a":"x","b":null}')));
run("lists", () => lists(parsed('{"a":[1,null]}')));
run("either", () => either(parsed('{"a":1,"b":"y","c":null}')));
run("undefined", () => gaps(holed));
run("counted", () => [Object.values(holed as Record<string, number>).length, Object.entries(holed as Record<string, string>).length]);
// A type without `null` refuses one; a boolean is only asked.
run("text", () => lengths(parsed('{"a":"xy"}')));
run("no text", () => lengths(parsed('{"a":"xy","b":null}')));
run("flags", () => flags(parsed('{"a":true,"b":null}')));
