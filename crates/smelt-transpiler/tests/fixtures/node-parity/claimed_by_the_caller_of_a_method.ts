export {};
const src: Record<string, unknown> = { b: "text", n: 5, nested: { q: 1 }, none: null };
class Store {
  constructor(private readonly held: Record<string, unknown>) {}
  get<T>(k: string): T { return this.held[k] as T; }
  static read<T>(k: string): T { return src[k] as T; }
}
const store = new Store(src);
const s = store.get<string>("missing"); console.log(s, typeof s, [s]);
const n = store.get<number>("b"); console.log(n, typeof n);
console.log([Store.read<string>("missing")], { n: Store.read<number>("b") }, store.get<string>("b").length);
