// A record used once at `any` in place of its argument list.
type Hook<A extends any[]> = { call: (...args: A) => string; tag: string };
function hook<A extends any[]>(cb: (...args: A) => string): Hook<A> {
  return { call: (...args) => cb(...args), tag: "t" };
}
const pair = hook((a: number, b: string) => a + b);
const none = hook(() => "none");
const all: Hook<any>[] = [pair, none];
function last(hooks: Hook<any>[]): Hook<any> { return hooks[hooks.length - 1]; }
console.log(pair.call(1, "x"), none.call(), last(all).call(), all[0].call(2, "y"));
for (const h of all) console.log(h.call(3, "z", true), h.tag);
interface Registry { byName: Map<string, Hook<any>>; }
const registry: Registry = { byName: new Map() };
registry.byName.set("pair", pair);
registry.byName.set("one", hook((s: string) => s + "!"));
console.log(registry.byName.get("pair")!.call(4, "w"), registry.byName.get("one")!.call("s"));
export {};
