export {};
// Where an erased `null` at a type without one differs from Node, as decided (`docs/null-and-undefined.md`).
const nul = (): any => JSON.parse("null");
function attempt(name: string, run: () => unknown): void {
  try {
    console.log(name, run());
  } catch (error) {
    console.log(name, "throws", error instanceof TypeError ? error.message : "another error");
  }
}
function ignored(text: string): number {
  return 1;
}
function early(): string {
  try {
    return nul();
  } catch (error) {
    return "caught inside";
  }
}

// It throws where it is converted; Node goes on with the `null`.
attempt("stored", () => {
  const value: string = nul();
  return typeof value;
});
attempt("computed", () => {
  const value: number = nul();
  return value + 1;
});
attempt("union", () => {
  const value: string | boolean = nul();
  return typeof value;
});
attempt("ignored argument", () => {
  const held: any = null;
  return ignored(held);
});
attempt("result in a try", () => early().length);
attempt("element", () => {
  const held: any = { xs: [1, null] };
  const xs: number[] = held.xs;
  xs.push(5);
  return held.xs.length;
});

attempt("walk left early", () => {
  for (const text of JSON.parse('["a", null]') as string[]) {
    return text;
  }
  return "none";
});
function first<T>(items: T[]): T {
  return items[0];
}
function size<T>(items: T[]): number {
  return items.length;
}
const loose: any[] = [null, "a"];
attempt("generic list", () => size<string>(loose));
attempt("generic result", () => {
  first<string>(loose);
  return "returned";
});
attempt("generic nullable", () => first<string | null>(loose) === null);

// A `boolean` reads it as `false`.
attempt("boolean", () => {
  const value: boolean = nul();
  return value;
});

// A `null` the source writes itself is the type's empty value.
attempt("written null", () => ignored(null as any));
attempt("written null read", () => {
  const value: string = null!;
  return value.length;
});
const none = null as unknown as string[];
function count(items: string[], pick: (item: string) => boolean): number {
  return items ? items.length : 0;
}
attempt("written null list", () => count(none, () => true));
attempt("written null function", () => count(["a"], null as unknown as (item: string) => boolean));
attempt("written null twice", () => ignored(null as unknown as any as string));
