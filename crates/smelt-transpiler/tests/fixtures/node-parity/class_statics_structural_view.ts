// A class value at an object type is the class itself: reads see later static
// writes, writes through the view land in the statics, and a static method
// answers a method property.
class Config {
  static version = 3;
  static label = "cfg";
  static describe(): string {
    return Config.label + Config.version;
  }
}
const o: { version: number; label: string } = Config;
Config.version = 9;
console.log(o.version);
o.version = 11;
o.label = "new";
console.log(Config.version, Config.label);

interface Described {
  describe(): string;
  version: number;
}
const d: Described = Config;
Config.version = 12;
console.log(d.describe(), d.version);
d.version = 13;
console.log(Config.version);

// Through parameters and returns, one object; an optional slot and a `try`.
interface Versioned {
  version: number;
}
class Base {
  static version = 1;
  static label = "base";
}
class Sub extends Base {
  static extra = 5;
}
function bump(v: Versioned): Versioned {
  v.version += 1;
  return v;
}
const r1 = bump(Base);
const r2 = bump(Base);
console.log(Base.version, r1 === r2, r1.version);
const maybe: Versioned | undefined = Base;
if (maybe) {
  maybe.version = 40;
}
console.log(Base.version);
try {
  const inTry: Versioned = Base;
  inTry.version = 50;
} catch (e) {
  console.log("unreachable", e);
}
console.log(Base.version);

// A wider property type converts each access.
interface Wide {
  version: number | string;
  label?: string;
}
const w: Wide = Base;
w.version = 60;
console.log(Base.version, w.version, w.label);
w.label = "relabelled";
console.log(Base.label, Object.keys(o).join(","));

// An inherited static reads the base's until the subclass writes its own.
const s: Versioned = Sub;
console.log(s.version, Sub.version);
Sub.version = 70;
console.log(s.version, Base.version);

// Static methods with arguments in every ABI, and one that throws.
interface Ops {
  count: number;
  add(a: number, s: string, xs: number[]): string;
  check(n: number): number;
}
class Tools {
  static count = 0;
  static add(a: number, s: string, xs: number[]): string {
    Tools.count += 1;
    return s + (a + xs.length);
  }
  static check(n: number): number {
    if (n < 0) {
      throw new Error("neg");
    }
    return n * 2;
  }
}
const ops: Ops = Tools;
console.log(ops.add(1, "x", [1, 2]), ops.count, Tools.count);
try {
  ops.check(-1);
} catch (e) {
  console.log("caught", (e as Error).message);
}
console.log(ops.check(4));

// A class declared in a function: each evaluation's statics, viewed.
function local(seed: number): string {
  class Local {
    static n = seed;
    static show(): string {
      return "n=" + Local.n;
    }
  }
  interface Shown {
    n: number;
    show(): string;
  }
  const v: Shown = Local;
  const again: Shown = Local;
  Local.n += 1;
  v.n += 10;
  return v.show() + " " + Local.n + " " + again.n + " " + (v === again);
}
console.log(local(1), local(5));
