// A subscript on an erased (`any`) receiver is a JavaScript property access,
// as on a typed one: only a canonical array index (an integral number, `-0`
// included since `ToString(-0)` is "0") names an element of an array or a
// character of a string. `1.5`, `-0.5`, `NaN`, `Infinity`, a negative index
// and an integer past the range name a property the value does not have, so
// the read is `undefined` (an erased negative key used to count back from the
// end). The typed reads of the same keys are
// examples/typescript/end-to-end/206_fractional_index_is_a_property_key.

// eslint-disable-next-line @typescript-eslint/no-explicit-any
function readErased(v: any, i: number): unknown {
  return v[i];
}

const xs: number[] = [10, 20, 30];
const s: string = "abc";
const keys: number[] = [1, -1, 1.5, -0.5, NaN, Infinity, -Infinity, -0, 2 ** 60, -(2 ** 60), 2];

for (const k of keys) {
  console.log(`any[${k}] = ${String(readErased(xs, k))}; anyString[${k}] = ${String(readErased(s, k))}`);
}

for (let i = 0; i < 6; i++) {
  const half = i / 2;
  console.log(`any[${i}/2] = ${String(readErased(xs, half))}; anyString[${i}/2] = ${String(readErased(s, half))}`);
}

// Keys of every type (the key becomes the property key `ToPropertyKey` makes),
// records, a named array property, a number receiver, `?.[key]` and `.at(i)`,
// which counts back from the end and truncates, unlike `v[i]`.
function at(value: any, key: any): unknown {
  return value[key];
}
function atNumber(value: any, index: number): unknown {
  return value[index];
}
function show(label: string, result: unknown): void {
  console.log(label, result === undefined ? "undefined" : JSON.stringify(result));
}
const list: any = [10, 20, 30];
const text: any = "héllo";
const record: any = { 0: "zero", "-1": "minus one", "1.5": "one and a half", NaN: "nan", true: "yes", null: "nil", undefined: "undef", length: 7 };
for (const key of [0, 2, 3, -1, 1.5, NaN, -0]) {
  show(`list[${Object.is(key, -0) ? "-0" : key}]`, atNumber(list, key));
  show(`text[${Object.is(key, -0) ? "-0" : key}]`, atNumber(text, key));
  show(`record[${Object.is(key, -0) ? "-0" : key}]`, atNumber(record, key));
}
for (const key of [1, "1", "01", "length", true, null, undefined, "-1"]) {
  show(`list[${String(key)}:${typeof key}]`, at(list, key));
  show(`text[${String(key)}:${typeof key}]`, at(text, key));
  show(`record[${String(key)}:${typeof key}]`, at(record, key));
}
const flagged: any = [1, 2];
flagged["-1"] = "named";
show("flagged[-1]", atNumber(flagged, -1));
show("number[0]", atNumber(5 as any, 0));
show("map.size via key", at({ size: 3 }, "size"));
function optional(value: any, key: any): unknown {
  return value?.[key];
}
function optionalText(value: any, index: number): string | undefined {
  return value?.[index];
}
for (const key of [1, -1, 1.5, NaN, "1", "01", true]) {
  show(`list?.[${String(key)}]`, optional(list, key));
  show(`record?.[${String(key)}]`, optional(record, key));
}
show("null?.[0]", optional(null, 0));
show("text?.[1]", optionalText(text, 1));
show("text?.[-1]", optionalText(text, -1));
show("list?.[-1] as text", optionalText(["a", "b"], -1));
// `.at(i)` counts a negative position back from the end and truncates, unlike `v[i]`.
function atErased(value: any, index: number): unknown {
  return value.at(index);
}
show("list.at(-1)", atErased(list, -1));
show("list.at(1.5)", atErased(list, 1.5));
show("text.at(-1)", atErased(text, -1));
