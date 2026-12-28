export {};
// An erased `null` handed to a type without `null` throws a TypeError where it is converted. Node throws at the first
// use of the value, so every case here uses it at once.
interface Row {
  name: string;
}
interface Holder {
  text: string;
}
const nul = (): any => JSON.parse("null");
const member = (): any => JSON.parse('{"a":null}');
function attempt(name: string, run: () => unknown): void {
  try {
    console.log(name, run());
  } catch (error) {
    console.log(name, "throws", error instanceof TypeError);
  }
}
function size(text: string): number {
  return text.length;
}
function memberCount<T>(value: T): number {
  return Object.keys(value as Record<string, unknown>).length;
}
function text(): string {
  return nul();
}

attempt("string", () => {
  const value: string = nul();
  return value.length;
});
attempt("number", () => {
  const value: number = nul();
  return value.toFixed(1);
});
attempt("bigint", () => {
  const value: bigint = nul();
  return value.toString();
});
attempt("symbol", () => {
  const value: symbol = nul();
  return value.description;
});
attempt("list", () => {
  const value: number[] = nul();
  return value.length;
});
attempt("tuple", () => {
  const value: [string, number] = nul();
  return value[0];
});
attempt("function", () => {
  const value: () => string = nul();
  return value();
});
attempt("record", () => {
  const value: Row = nul();
  return value.name;
});
attempt("dictionary", () => {
  const value: Record<string, number> = nul();
  return value.a;
});
attempt("map", () => {
  const value: Map<string, number> = nul();
  return value.size;
});
attempt("set", () => {
  const value: Set<string> = nul();
  return value.size;
});
attempt("date", () => {
  const value: Date = nul();
  return value.getTime();
});
attempt("pattern", () => {
  const value: RegExp = nul();
  return value.source;
});
attempt("url", () => {
  const value: URL = nul();
  return value.href;
});
attempt("headers", () => {
  const value: Headers = nul();
  return value.has("a");
});
attempt("bytes", () => {
  const value: Uint8Array = nul();
  return value.length;
});
attempt("union", () => {
  const value: string | number[] = nul();
  return value.length;
});

attempt("argument", () => size(nul()));
attempt("generic argument", () => memberCount(nul()));
attempt("generic record", () => memberCount({ a: 1, b: null }));
attempt("generic list", () => memberCount(["a"]));
attempt("result", () => text().length);
attempt("member", () => {
  const value = member() as { a: string };
  return value.a.length;
});
attempt("assertion", () => (nul() as string).length);
attempt("element", () => {
  const values: string[] = JSON.parse('["a",null]');
  return values.map((value) => value.length).join();
});
attempt("pushed", () => {
  const values: string[] = [];
  values.push(nul());
  return values[0].length;
});
attempt("map value", () => {
  const values = new Map<string, string>();
  values.set("k", nul());
  return values.get("k")!.length;
});
attempt("map key", () => {
  const values = new Map<string, number>();
  values.set(nul(), 1);
  return [...values.keys()][0].length;
});
attempt("field", () => {
  const holder: Holder = { text: nul() };
  return holder.text.length;
});

// The types that have a `null` take it, and so does what asks for a truth value.
attempt("nullable", () => {
  const value: string | null = nul();
  return value === null;
});
attempt("nullable union", () => {
  const value: string | number | null = nul();
  return value === null;
});
attempt("unknown", () => {
  const value: unknown = nul();
  return value === null;
});
attempt("nullable elements", () => {
  const values: (string | null)[] = JSON.parse('["a",null]');
  return values.map((value) => value ?? "none").join();
});
attempt("default", () => {
  const value: string = member().a ?? "default";
  return value;
});
attempt("predicate", () => {
  const rows: any[] = JSON.parse('[{"on":null},{"on":true}]');
  return rows.filter((row): boolean => row.on).length;
});
attempt("condition", () => {
  const flag: boolean = member().a && member().a.b;
  return flag ? "yes" : "no";
});
attempt("missing item", () => Array.from({ length: 2 }, (item: string, index: number) => index).join());
