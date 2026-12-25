class Store<S> {
  subs = new Set<(state: S, before: S) => void>();
  named = new Map<string, (state: S) => string>();
  constructor(public state: S) {}
  set(state: S): void { const before = this.state; this.state = state; for (const sub of this.subs) sub(state, before); }
  text(name: string): string { return this.named.get(name)?.(this.state) ?? "none"; }
}
const store = new Store<string | null>("a");
store.subs.add((now, before) => console.log("sub", now, before)); store.named.set("up", (s) => (s ?? "nil").toUpperCase());
const any: any = store;
any.subs.add((now: unknown) => console.log("late", now)); any.named.set("twice", (s: string) => s + s);
any.set("b"); console.log(store.subs.size, store.text("twice"), store.text("up"), any.text("no"));
any.subs = new Set([(now: unknown) => console.log("own", now)]); any.named = new Map([["only", (s: string) => "only " + s]]);
store.set("c"); console.log(store.subs.size, store.text("only"), store.text("up"), any.subs === store.subs);
const f: any = (now: unknown) => console.log("f", now);
any.subs.add(f); any.subs.add(f); console.log(any.subs.size, any.subs.has(f), store.subs.size); store.set("d");
console.log(any.subs.delete(f), any.subs.delete(f), store.subs.size, any.named.has("only"), any.named.has("no"), any.named.delete("only"), store.named.size);
let seen = 0; for (const sub of any.subs) seen += typeof sub === "function" ? 1 : 0; any.subs.clear(); console.log(seen, store.subs.size);
export {};
