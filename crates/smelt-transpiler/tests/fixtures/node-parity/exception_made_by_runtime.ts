// No `DOMException` is named as a value: the runtime alone makes them.
for (const text of ["*", "abcde", "YQ"]) {
  try { console.log(atob(text)); } catch (e) {
    const made = e as DOMException;
    console.log(made.name, made.code, made.message);
  }
}
const copied: unknown = Symbol("s");
try { console.log(structuredClone(copied)); } catch (e) {
  const made: any = e;
  console.log(made.name, made.code, made.message, made instanceof Error, String(made));
}
