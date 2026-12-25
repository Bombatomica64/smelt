// A format string that only the running program knows.
class Named { x = 1; toString() { return "named!"; } }
class Plain { x = 1; inner = { deep: 1 }; }
class Json { toJSON() { return { j: 1 }; } }

const given = (format: string) => format;
const nested = { a: 1, b: { c: { d: { e: 1 } } } };
const list = [1, 2, 3];
const none: number | undefined = undefined;
const nil: string | null = null;
const flag: boolean = true;

for (const format of ["%s", "%d", "%i", "%f", "%j", "%O", "%o", "%c", "%x", "plain", "%", "%%", "é%s€", "<%s>%%"]) {
  const spec = given(format);
  console.log(spec, "42.5px");
  console.log(spec, 1.5);
  console.log(spec, -0);
  console.log(spec, none);
  console.log(spec, nil);
  console.log(spec, flag);
  console.log(spec, nested);
  console.log(spec, list);
  console.log(spec, new Named());
  console.log(spec, new Plain(), "rest");
  console.log(spec, new Json(), nested);
}
for (const format of ["%s", "%d", "%i", "%f", "%O"]) console.log(given(format), 12n);
console.log(given("%s %d %s"), "a", 2);
console.log(given("%s %s"), 1, 2, 3, { a: 1 });
console.log(given("%s"));
console.log(given("%%"));

// The first argument may be a string, or may not.
const either = (index: number): string | number => (index > 0 ? "<%s>" : 5);
console.log(either(1), "x");
console.log(either(0), "x");
const maybe = (index: number): string | undefined => (index > 0 ? "<%s>" : undefined);
console.log(maybe(1), "x");
console.log(maybe(0), "x");
const raw: unknown = "<%s>";
console.log(raw, "x", raw);
const other: unknown = { "%s": 1 };
console.log(other, "x");
const label = `${list.length}/${flag}`;
console.log(label, "%s");
console.log(`${given("%s")}!`, "x");

// `console` held as a value.
const print = console.log;
print("%s is %d", "n", 3, "rest");
[["%s", "a"], ["b", "%s"]].forEach((pair) => print(pair[0], pair[1]));
for (const index of [0, 1]) console.log(given("%s|%O"), index > 0 ? new Plain() : null, index > 0 ? new Json() : null);

// Arguments no primitive holds: containers, options, a generic's value.
const show = <T>(format: string, value: T, wrapped: T[]) => console.log(format, value, wrapped);
for (const format of ["%s", "%j", "%O", "-"]) {
  const spec = given(format);
  console.log(spec, new Map([["a", list]]));
  console.log(spec, new Set(["a", "b"]));
  console.log(spec, [1, "x"] as [number, string]);
  console.log(spec, [1, null] as (number | null)[]);
  console.log(spec, list.length > 2 ? nested : null);
  console.log(spec, Symbol("q"));
  console.log(spec, raw);
  show(spec, 1, [2]);
  show(spec, "t", ["u"]);
}
type Loose = string | { a: number } | undefined;
const loose = (index: number): Loose => (index === 0 ? "<%s>" : index === 1 ? { a: 1 } : undefined);
for (const index of [0, 1, 2]) console.log(loose(index), "x");
const strict = (index: number): string | { a: number } => (index === 0 ? "<%s>" : { a: 1 });
for (const index of [0, 1]) console.error(strict(index), "x");
for (const index of [0, 1]) console.log(strict(index), "x");

// An untyped value that may also be absent.
class Slot<T> { value: T | null; constructor(value: T | null) { this.value = value; } }
const words = new Slot<string>("x");
const nothing = new Slot<string>(null);
const rows = new Slot<(string | number)[]>([1, "y"]);
const slots: Slot<unknown>[] = [words, nothing, rows];
for (const slot of slots) for (const format of ["%s", "%j", "%d", "-"]) console.log(given(format), slot.value, slot.value);
