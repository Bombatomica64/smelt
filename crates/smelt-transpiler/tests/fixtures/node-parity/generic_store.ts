const log: string[] = [];
class Store<S> {
  private subs = new Set<(state: S, before: S) => void>();
  private state: S;
  constructor(state: S) { this.state = state; }
  get(): S { return this.state; }
  set(next: (state: S) => S): void { const before = this.state; this.state = next(before); this.subs.forEach((sub) => sub(this.state, before)); }
  subscribe(sub: (state: S, before: S) => void): () => boolean { this.subs.add(sub); return () => this.subs.delete(sub); }
  select<R>(pick: (state: S) => R): () => R { return () => pick(this.state); }
}
const st = new Store({ n: 1 }); const stop = st.subscribe((s, b) => { log.push(`${b.n}>${s.n}`); });
const pick = st.select((s) => s.n * 10); st.set((s) => ({ n: s.n + 1 })); st.set(() => ({ n: 7 })); console.log(stop(), stop(), pick(), log);
const nums = new Store(5); const all: ((v: number) => number)[] = [(v) => v + 1, Math.sqrt, (v) => v * 2];
for (const f of all) nums.set(f); console.log(nums.get(), [1, 4].map(all[1]), nums.select(all[0])());
