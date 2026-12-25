type User = { name: string; age: number };
class Store<S> {
  protected subs = new Set<(state: S, before: S) => void>();
  constructor(protected state: S) {}
  set(next: (state: S) => S): void { const before = this.state; this.state = next(before); this.subs.forEach((sub) => sub(this.state, before)); }
  subscribe(sub: (state: S, before: S) => void): () => boolean { this.subs.add(sub); return () => this.subs.delete(sub); }
  select<R>(pick: (state: S) => R): () => R { return () => pick(this.state); }
  watch<R>(pick: (state: S) => R, seen: (now: R, before: R) => void): () => boolean {
    return this.subscribe((state, before) => { const a = pick(state), b = pick(before); if (a !== b) seen(a, b); });
  }
  pair<A, B>(a: (state: S) => A, b: (state: S, first: A) => B): () => [A, B] { return () => { const x = a(this.state); return [x, b(this.state, x)]; }; }
}
class Named extends Store<User[]> {
  first<R>(pick: (user: User, all: User[]) => R): () => R { return () => pick(this.state[0], this.state); }
}
const log: string[] = [];
const users = new Named([{ name: "ada", age: 3 }]);
const names = users.select((all) => all.map((u) => u.name).join("+"));
const stop = users.watch((all) => all.length, (now, before) => { log.push(`${before}->${now}`); });
const older = users.first((u, all) => ({ ...u, age: u.age + all.length }));
users.set((all) => [...all, { name: "bob", age: 4 }]);
users.set((all) => all.map((u) => ({ ...u, age: u.age * 2 })));
console.log(names(), log, older(), stop(), stop());
const text = new Store<string | null>(null);
const size = text.select((s) => s?.length ?? -1);
const both = text.pair((s) => s ?? "none", (s, first) => first.length + (s === null ? 100 : 0));
console.log(size(), both()); text.set(() => "four"); console.log(size(), both());
const pickAny = (s: { n: number }): number | undefined => (s.n > 1 ? s.n : undefined);
const nums = new Store({ n: 1 }); const opt = nums.select(pickAny);
console.log(opt()); nums.set((s) => { s.n += 5; return s; }); console.log(opt());
function through<T>(start: T, step: (t: T) => T): () => T { const s = new Store(start); const get = s.select((x) => x); s.set(step); return get; }
console.log(through(2, (n) => n + 1)(), through("a", (n) => n + "b")(), through({ k: [1] }, (o) => ({ k: [...o.k, 2] }))());
