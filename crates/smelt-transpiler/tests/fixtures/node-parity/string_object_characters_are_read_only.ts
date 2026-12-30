// The characters and the length of a `String` object are its own properties, which nothing changes.
export {};
const text = new String("ab");
const at = 1;
console.log(text[0], text[at], text[2], text.length, 0 in text, 2 in text);
function first(s: String): string {
  return s[0];
}
function charAt(s: String, i: number): string | undefined {
  return s[i];
}
console.log(first(text), first("xy"), charAt(text, 1), charAt(text, 5), charAt("xy", 1));
const held: any = text;
const attempt = (run: () => unknown): void => {
  try {
    run();
    console.log("made");
  } catch (error) {
    console.log(error instanceof TypeError, (error as Error).message);
  }
};
attempt(() => { held[0] = "z"; });
attempt(() => { (text as any)[at] = "z"; });
attempt(() => { held["0"] = "a"; });
attempt(() => { held.length = 5; });
attempt(() => Object.assign(held, { 0: "q" }));
attempt(() => Object.defineProperty(held, 0, { value: "q" }));
attempt(() => Object.defineProperty(held, 0, { value: "a" }));
attempt(() => { held[7] = "far"; });
attempt(() => { held.extra = 1; });
console.log(Reflect.set(held, 0, "z"), Reflect.set(held, "other", 2));
console.log(held[0], held[7], held.extra, held.other, String(text), text.length);
