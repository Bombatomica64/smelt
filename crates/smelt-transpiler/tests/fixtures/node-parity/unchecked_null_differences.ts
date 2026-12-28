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
