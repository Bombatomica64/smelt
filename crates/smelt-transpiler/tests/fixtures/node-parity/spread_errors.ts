export {};
class CodeError extends Error {
  code = 7;
  constructor(message: string) {
    super(message);
    this.name = "CodeError";
  }
}
class Deep extends CodeError {
  detail: string | undefined;
  tags: string[] = ["a"];
}
class Plain extends TypeError {}
class Shared extends Error {
  count = 0;
  bump(): void {
    this.count += 1;
  }
}
class Caused extends Error {
  constructor(message: string, cause: unknown) {
    super(message, { cause });
  }
}
function show(name: string, value: object): void {
  console.log(name, Object.keys(value).join(), JSON.stringify(value), "message" in value);
}
const error = new CodeError("m");
show("spread", { ...error });
show("spread after", { ...error, message: "own" });
show("spread before", { ...{ message: "own" }, ...error });
show("assign", Object.assign({}, error));
const deep = new Deep("d");
show("deep", { ...deep });
show("plain", { ...new Plain("p") });
const shared = new Shared("s");
const again = shared;
again.bump();
show("shared", { ...shared });
show("caused", { ...new Caused("c", 1) });
const { ...rest } = error;
show("rest", rest);
const list: unknown[] = [error, deep, shared];
for (const item of list)
  console.log(
    item instanceof Error,
    item instanceof CodeError,
    JSON.stringify(item),
    (item as Error).message,
  );
const errors: CodeError[] = [error, deep];
const erased: unknown[] = errors;
console.log(erased.map((item) => item instanceof Error && item.message).join(), JSON.stringify(errors));
const byName: Record<string, CodeError> = { a: error };
console.log(JSON.stringify(byName), JSON.stringify(new Map([["a", error]]).get("a")));
console.log(Object.entries({ ...error }).join("|"), Object.values({ ...deep }).length);
const c = { ...error };
console.log(c.code, c.name, c.message);
function spread<T extends object>(value: T): object {
  return { ...value };
}
show("generic", spread(error));
show("erased", { ...(error as any) });
class Named extends Blob {
  label = "l";
}
const blobs: unknown[] = [new Named(["abc"])];
console.log(blobs[0] instanceof Blob, Object.keys({ ...new Named(["abc"]) }).join());
