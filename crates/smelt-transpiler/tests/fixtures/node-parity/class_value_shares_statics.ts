class Config {
  static version = 3;
  static build = 7;
  static bump(): number { return Config.version + 1; }
}
const o: { version: number } = Config;
Config.version = 9;
console.log(o.version);
o.version = 11;
console.log(Config.version, Config.bump());
const both: { version: number; build: number } = Config;
both.build = 8;
console.log(Object.keys(both).join(","), JSON.stringify({ ...both }), Config.build);
for (const key in both) console.log("key", key);

interface Maker { make(): string; }
class Factory { static make(): string { return "made"; } }
const h: Maker = Factory;
console.log(h.make());

const byName = Config as unknown as Record<string, () => number>;
console.log(byName["bump"](), byName["missing"] === undefined);

class Sub extends Config { static extra = 1; }
const s: { version: number; extra: number } = Sub;
console.log(s.version, s.extra, Object.keys(s).join(","));
s.extra = 2;
console.log(Sub.extra);

function make(n: number): { count: number } {
  class Counter { static count = n; }
  const view: { count: number } = Counter;
  Counter.count += 1;
  return view;
}
const made = make(4);
console.log(made.count);

// Near miss: a plain object at the same type is its own object.
const plain: { version: number } = { version: 1 };
plain.version = 2;
console.log(plain.version, Config.version, Object.keys(plain).join(","));
