// A typed list is written where only `unknown` or `any` is known of it.
type Row = { name: string };

function show(label: string, nums: number[]): void {
  console.log(label, nums.length, nums);
}

function cut(value: unknown): void {
  if (Array.isArray(value)) value.splice(0, 1, 42);
}

const by_test: number[] = [3, 1, 2];
cut(by_test);
show("test", by_test);

function by_reflection(value: unknown): void {
  if (!Array.isArray(value)) return;
  Reflect.set(value, "0", 7);
  Object.defineProperty(value, "1", { value: 8, writable: true, enumerable: true, configurable: true });
  value.length = 2;
}
const reflected: number[] = [3, 1, 2];
by_reflection(reflected);
show("reflection", reflected);

function by_assertion(value: unknown): void {
  const items = value as any[];
  items[0] = 42;
  items.reverse();
}
const asserted: number[] = [3, 1, 2];
by_assertion(asserted);
show("assertion", asserted);

function by_parameter(items: unknown[]): void {
  items.push(9);
}
function through_any(value: any): void {
  by_parameter(value);
}
const passed: number[] = [3];
through_any(passed);
show("parameter", passed);

// The write is in a `try`, or in a loop that closes its iterator.
function in_a_try(value: unknown): void {
  try {
    (value as unknown[]).splice(0, 2);
    if (Array.isArray(value)) Reflect.set(value, "0", 5);
  } finally {
    console.log("tried");
  }
}
const tried: number[] = [3, 1, 2];
in_a_try(tried);
show("try", tried);

function* every(): Generator<unknown> {
  yield tried;
}
for (const item of every()) cut(item);
for (const item of every()) if (Array.isArray(item)) item.splice(1, 0, 6);
show("loop", tried);

// The list is inside another value.
const inner: number[] = [3, 1, 2];
const holder = { items: inner };
cut((holder as { items: unknown }).items);
for (const item of [inner] as unknown[]) if (Array.isArray(item)) item.splice(0, 1);
const table = new Map<string, number[]>([["a", inner]]);
function in_a_map(value: unknown): void {
  if (value instanceof Map) cut(value.get("a"));
}
in_a_map(table);
show("inside", inner);

// A type parameter stands for it.
function generic<T>(value: T): void {
  const seen: unknown = value;
  if (Array.isArray(seen)) seen.splice(0, 1);
}
function each<T>(values: T[], use: (value: T) => void): void {
  for (const value of values) use(value);
}
const lent: number[] = [3, 1, 2];
generic(lent);
each([lent], (value: unknown) => {
  if (Array.isArray(value)) value.splice(0, 1);
});
show("generic", lent);

// The typed list is written while the untyped one is held, and back.
function both(value: unknown, nums: number[]): string {
  if (!Array.isArray(value)) return "";
  value.splice(0, 1);
  nums.push(9);
  value.length = value.length + 1;
  nums[2] = 4;
  return `${value.length} ${nums.length} ${value.join()} ${nums.join()} ${value === nums}`;
}
const shared: number[] = [3, 1];
console.log(both(shared, shared));

// Its elements are records, the same ones on both sides.
function rename(value: unknown): void {
  if (!Array.isArray(value)) return;
  value.splice(1, 0, { name: "new" });
  value[0].name = "first";
}
const rows: Row[] = [{ name: "a" }, { name: "b" }];
const [first] = rows;
rename(rows);
console.log(rows.map((row) => row.name).join(), first.name);

// An untyped object is read as a typed list in a `try`.
function parsed(text: string): string {
  const read: any = JSON.parse(text);
  try {
    const nums: number[] = read.nums;
    nums.push(5);
    return JSON.stringify(read);
  } catch {
    return "refused";
  }
}
console.log(parsed('{"nums":[1]}'));
