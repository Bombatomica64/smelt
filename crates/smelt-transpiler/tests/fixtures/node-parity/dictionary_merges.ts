// Dictionaries, records and maps merged into a dictionary of another value type.
interface Point { x: number; y: number }
type Wide = Record<string, number | string>;

const p: Point = { x: 1, y: 2 };
const fromInterface: Wide = { ...p };
fromInterface.z = "z";
console.log(JSON.stringify(fromInterface));
const sameWidth: Record<string, number> = { ...p };
console.log(JSON.stringify(sameWidth));

const m = new Map<string, number>([["a", 1], ["b", 2]]);
const fromMap: Wide = Object.fromEntries(m);
fromMap.c = "c";
console.log(JSON.stringify(fromMap));
const spreadMap: Wide = { ...Object.fromEntries(m), d: "d" };
console.log(JSON.stringify(spreadMap));

const nums: Record<string, number> = { a: 1, b: 2 };
const texts: Record<string, string> = { b: "two", c: "three" };
const both: Wide = { ...nums, ...texts };
console.log(JSON.stringify(both));
const swapped = { ...texts, ...nums };
console.log(JSON.stringify(swapped));

const assigned = Object.assign({}, nums);
console.log(JSON.stringify(assigned));
const assignedWide: Wide = Object.assign({}, nums);
assignedWide.a = "changed";
console.log(JSON.stringify(assignedWide), nums.a);
const assignedBoth: Wide = Object.assign({}, nums, texts);
console.log(JSON.stringify(assignedBoth));

const maybe: Record<string, number> | undefined = m.size > 1 ? nums : undefined;
const fromMaybe: Wide = { ...maybe, e: "e" };
console.log(JSON.stringify(fromMaybe));

const nested: Record<string, unknown> = { ...nums, inner: { ...texts } };
console.log(JSON.stringify(nested));
{
  const nums: Record<string, number> = { a: 1, b: 2 };
  const texts: Record<string, string> = { b: "two", c: "three" };
  const flags: Record<string, boolean> = { d: true };
  const fromLiteral: Record<string, number | string> = Object.assign({}, nums, texts);
  console.log(JSON.stringify(fromLiteral));
  const three = Object.assign({}, nums, texts, flags);
  console.log(JSON.stringify(three), Object.keys(three).join());
  const reversed = Object.assign({}, texts, nums);
  console.log(JSON.stringify(reversed));
  const target: Record<string, unknown> = { z: null };
  const back = Object.assign(target, nums, texts);
  console.log(JSON.stringify(target), back === target);
  const lists: Record<string, number[]> = { l: [1] };
  const mixed = Object.assign({}, nums, lists);
  lists.l.push(2);
  console.log(JSON.stringify(mixed));
  console.log(JSON.stringify(Object.assign({}, { p: 1 }, { q: "q" }, texts)));
  console.log(JSON.stringify(Object.assign({}, { p: 1 }, { q: "q" })));
  console.log(JSON.stringify(Object.assign({}, nums, {})), JSON.stringify(Object.assign({}, {}, nums)));
}
