// A record of functions read back from an erased value: the members are functions.
type Calls = Record<string, (...xs: number[]) => number>;
type Later = Record<string, (...xs: number[]) => Promise<number>>;
function made(extra: unknown) { const base = extra as object; return { ...base, sum: (...xs: number[]) => xs.length } as unknown as Calls; }
const c = made({ twice: (x: number) => x * 2 });
console.log(c["sum"](1, 2, 3), c["twice"](4), Object.keys(c).join());
function wrap<P extends unknown[], R>(call: (...p: P) => R) {
  const inner = { call: (x: unknown) => x, idle: true };
  return { ...inner, call: async (...params: P) => call(...params) };
}
const w = wrap((a: string, b: number) => a + b);
void w.call("a", 1).then((x) => { console.log(x, w.idle); });
const l = { go: async (x: number) => x + 1 } as unknown as Later;
void l["go"](1).then((x) => { console.log("later", x); });
