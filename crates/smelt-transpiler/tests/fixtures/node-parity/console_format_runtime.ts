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
[["%s", "a"], ["b", "%s"]].forEach((pair) => console.log(...(pair as [string, string])));
