// An `async` method read as a value is a function returning a promise: every
// handle to it (bound, stored in a field, passed as a callback, read for its
// `length`) settles with what the method returns, and its throw rejects the
// promise instead of escaping the call.
class Api {
  base = 10;
  async load(n: number): Promise<number> { return this.base + n; }
  sync(n: number): number { return this.base - n; }
  static async twice(n: number): Promise<number> { return n * 2; }
  arrowField = async (n: number): Promise<number> => this.base * n;
  async fail(reason: string): Promise<number> {
    if (reason.length > 0) throw new Error(reason);
    return 0;
  }
  check(n: number): number {
    if (n < 0) throw new Error("negative");
    return n;
  }
}
const api = new Api();
const loader = api.load.bind(api);
const m: (n: number) => Promise<number> = (n) => api.load(n);
const viaField = { run: api.load.bind(api) };
console.log(await loader(1), await m(2), await viaField.run(3), api.load.length);

// An unbound static async method as a callback, an async arrow field.
const doubled = await Promise.all([1, 2].map(Api.twice));
console.log(doubled.join(","), await api.arrowField(4));
const stored = { f: api.arrowField };
console.log(await stored.f(5));

// A rejecting async method value; near-misses: synchronous method values,
// throwing and not.
const failing = api.fail.bind(api);
const settled = await failing("boom").then(
  (value) => `value ${value}`,
  (error: unknown) => `rejected ${error instanceof Error ? error.message : "?"}`,
);
const checker = api.check.bind(api);
let caught = "none";
try {
  checker(-1);
} catch (error) {
  caught = error instanceof Error ? error.message : "?";
}
console.log(settled, await failing(""), api.sync.bind(api)(1), checker(3), caught);
