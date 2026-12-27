// A record used once at `any` in place of its argument list.
type Handle<A extends any[]> = { call: (...args: A) => string; tag: string };
function make<A extends any[]>(cb: (...args: A) => string): Handle<A> {
  return { call: (...args) => cb(...args), tag: "t" };
}
const pair = make((a: number, b: string) => a + b);
const none = make(() => "none");
const all: Handle<any>[] = [pair, none];
function last(handles: Handle<any>[]): Handle<any> { return handles[handles.length - 1]; }
console.log(pair.call(1, "x"), none.call(), last(all).call(), all[0].call(2, "y"));
for (const h of all) console.log(h.call(3, "z", true), h.tag);
interface Registry { byName: Map<string, Handle<any>>; }
const registry: Registry = { byName: new Map() };
registry.byName.set("pair", pair);
registry.byName.set("one", make((s: string) => s + "!"));
console.log(registry.byName.get("pair")!.call(4, "w"), registry.byName.get("one")!.call("s"));
export {};
