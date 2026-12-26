interface Relay<A extends unknown[]> { readonly name: string; send: (...args: A) => string; alter: (tag: string, ...args: A) => string }
function relay<A extends unknown[]>(name: string, f: (...args: A) => string): Relay<A> {
  return { name, send: (...args) => f(...args), alter: (tag, ...args) => tag + f(...args) };
}
const r = relay("r", (a: number, b: string, c: boolean) => `${a + 1}${b.length}${c}`);
console.log(r.name, r.send(1, "abc", true), r.alter("t", 2, "z", false));
const held = r.send;
console.log(held(5, "", true));
const alias: Relay<[number, string, boolean]> = r;
console.log(alias.send(7, "q", false));
const list: Relay<[string]>[] = [relay("a", (s: string) => s + "!"), relay("b", (s: string) => s + "?")];
for (const x of list) console.log(x.name, x.send("hey"), x.alter("-", "yo"));
export {};
