// A list, record, Map or Set of functions that untyped code makes, held and changed by typed code.
{
  type Hook = (n: number) => number;
  interface Bag {
    m?: Map<string, Hook>;
    s?: Set<Hook>;
  }
  class Reg {
    m: Map<string, Hook> = new Map();
    s: Set<Hook> = new Set();
    keep(b: Bag): number {
      if (b.m) {
        this.m = b.m;
        this.m.set("k", (n) => n + 6);
      }
      if (b.s) {
        this.s = b.s;
        this.s.add((n) => n);
      }
      return this.m.size + this.s.size;
    }
    take(m: Map<string, Hook>): number {
      this.m = m;
      m.set("t", (n) => n * 2);
      return m.size;
    }
  }
  const reg: any = new Reg();
  const bag: any = { m: new Map(), s: new Set() };
  console.log(reg.keep(bag), bag.m.size, bag.s.size, bag.m.get("k")(1));
  const m: any = new Map();
  console.log(reg.take(m), m.get("t")(4));
  m.set("u", (n: number) => n - 1);
  console.log(reg.m.get("u")(1));
}

{
  type Hook = (n: number) => number;
  interface Bag {
    hooks?: Hook[];
    by?: Record<string, Hook>;
    m?: Map<string, Hook>;
    s?: Set<Hook>;
  }
  class Reg {
    by: Record<string, Hook> = {};
    m: Map<string, Hook> = new Map();
    s: Set<Hook> = new Set();
    hooks: Hook[] = [];
    keep(b: Bag): number {
      if (b.by) this.by = b.by;
      if (b.m) this.m = b.m;
      if (b.s) this.s = b.s;
      if (b.hooks) this.hooks = b.hooks;
      return 1;
    }
  }
  const reg: any = new Reg();
  const t = (n: string, b: any): void => {
    try {
      console.log(n, reg.keep(b));
    } catch (e) {
      console.log(n, (e as Error).message);
    }
  };
  t("by", { by: {} });
  t("by1", { by: { a: (n: number) => n } });
  t("m", { m: new Map() });
  t("m1", { m: new Map([["a", (n: number) => n]]) });
  t("s", { s: new Set() });
  t("h", { hooks: [] });
  t("h1", { hooks: [(n: number) => n + 1] });
}

{
  type Hook = (n: number) => number;
  interface Bag {
    hooks: Hook[];
    by?: Record<string, Hook>;
    m?: Map<string, Hook>;
  }
  class Reg {
    hooks: Hook[] = [];
    by: Record<string, Hook> = {};
    m: Map<string, Hook> = new Map();
    one: Hook | null = null;
    keep(b: Bag): number {
      this.hooks = b.hooks;
      this.hooks.push((n) => n * 100);
      if (b.by) {
        this.by = b.by;
        this.by["k"] = (n) => n + 5;
      }
      if (b.m) {
        this.m = b.m;
        this.m.set("k", (n) => n + 6);
      }
      this.one = b.hooks[0]!;
      return this.hooks.length;
    }
  }
  const reg: any = new Reg();
  const bag: any = { hooks: [(n: number) => n + 1], by: {}, m: new Map() };
  console.log(reg.keep(bag), bag.hooks.length);
  console.log(reg.hooks[1](2), reg.hooks[0](2), reg.one(3));
  console.log(reg.by.k(1), bag.by.k(1));
  console.log(reg.m.get("k")(1), bag.m.get("k")(1));
  const f = reg.hooks[1];
  console.log(f(3), typeof f, reg.hooks.map((h: any) => h(1)).join());
}

{
  type Hook = (n: number) => number;
  interface Bag {
    hooks: Hook[];
    by: Record<string, Hook>;
    m: Map<string, Hook>;
    s: Set<Hook>;
  }
  const raw: any = {
    hooks: [(n: number) => n + 1],
    by: { a: (n: number) => n + 2 },
    m: new Map([["k", (n: number) => n + 3]]),
    s: new Set([(n: number) => n + 4]),
  };
  const b: Bag = raw;
  console.log(b.hooks.map((h) => h(1)).join(), b.by.a(1), b.m.get("k")!(1), [...b.s].map((h) => h(1)).join());
}

{
  type Hook = (n: number) => number;
  interface Bag {
    hooks: Hook[];
    m?: Map<string, Hook>;
    s?: Set<Hook>;
  }
  class Reg {
    all: Bag[] = [];
    n = 0;
    take(b: Bag): number {
      this.all.push(b);
      let t = 0;
      for (const h of b.hooks) t += h(1);
      if (b.m) for (const h of b.m.values()) t += h(1);
      for (const h of b.s ?? []) t += h(1);
      b.hooks.push((x) => x);
      return t;
    }
    many(bs: Bag[]): number {
      return bs.reduce((t, b) => t + this.take(b), 0);
    }
  }
  const r: any = new Reg();
  const raw: any = {
    hooks: [(n: number) => n + 1],
    m: new Map([["k", (n: number) => n + 3]]),
    s: new Set([(n: number) => n + 4]),
  };
  console.log(r.take(raw), raw.hooks.length, r.all[0].hooks.length, r.all[0] === raw);
  raw.hooks.push((n: number) => n + 50);
  console.log(r.take(raw), raw.hooks.length);
}

{
  class Reg {
    m: Map<string, number> = new Map();
    s: Set<string> = new Set();
    d: Map<string, { n: number }> = new Map();
    take(m: Map<string, number>, s: Set<string>): number {
      this.m = m;
      this.s = s;
      m.set("t", 1);
      s.add("t");
      return m.size * 10 + s.size;
    }
    deep(d: Map<string, { n: number }>): number {
      this.d = d;
      let t = 0;
      for (const v of d.values()) {
        v.n++;
        t += v.n;
      }
      return t;
    }
  }
  const r: any = new Reg();
  const m: any = new Map([["a", 5]]);
  const s: any = new Set(["q"]);
  m.set("b", 6);
  s.add("w");
  console.log(r.take(m, s), m.size, s.has("t"), m.get("t"), [...m.keys()].join(), [...s].join());
  m.set("z", 9);
  m.delete("a");
  s.delete("q");
  console.log(r.m.size, r.m.get("z"), r.m.has("a"), r.s.has("q"), r.m === m, r.s === s);
  console.log(r.take(m, s), m.size);
  const d: any = new Map();
  d.set("k", { n: 1 });
  const inner = d.get("k");
  console.log(r.deep(d), inner.n, d.get("k") === inner);
  inner.n = 40;
  console.log(r.d.get("k").n);
  const typed: Map<string, number> = new Map([["x", 1]]);
  console.log(r.take(typed, new Set()), typed.size, r.m === typed);
  m.clear();
  console.log(m.size, JSON.stringify([...typed]));
  const w: any = new Map([["bad", "text"]]);
  w.forEach((v: any, k: any) => console.log(k, v));
}

{
  interface Bag {
    hooks: ((n: number) => number)[];
    m?: Map<string, number>;
  }
  class Reg {
    all: Bag[] = [];
    many(bs: Bag[]): number {
      return bs.length;
    }
    one(b: Bag): number {
      return b.hooks.length;
    }
  }
  const r: any = new Reg();
  console.log(r.one({ hooks: [] }));
  console.log(r.one({ hooks: [(n: number) => n + 7] }));
}
