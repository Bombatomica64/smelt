// Objects whose own conversion or getter changes the list they are read from.
const run = (name: string, f: () => string): void => {
  try {
    console.log(name, f());
  } catch (e) {
    console.log(name, String(e));
  }
};
class T {
  n: number;
  constructor(n: number) {
    this.n = n;
  }
  toString(): string {
    ts.pop();
    return "t" + String(this.n);
  }
}
let ts: T[] = [];
const fresh = (): void => {
  ts = [new T(1), new T(2), new T(3)];
};
run("template", () => {
  fresh();
  return `${ts[0]}` + ts.length;
});
run("String", () => {
  fresh();
  return String(ts[1]) + ts.length;
});
run("concat", () => {
  fresh();
  return "a" + ts[1] + ts.length;
});
run("method", () => {
  fresh();
  return ts[1].toString() + ts.length;
});
run("join", () => {
  fresh();
  return ts.join("-") + ts.length;
});
run("list text", () => {
  fresh();
  return String(ts) + ts.length;
});
run("list template", () => {
  fresh();
  return `${ts}` + ts.length;
});
class J {
  n: number;
  constructor(n: number) {
    this.n = n;
  }
  toJSON(): number {
    js.pop();
    return this.n;
  }
}
let js: J[] = [];
const freshJ = (): void => {
  js = [new J(1), new J(2), new J(3)];
};
run("json item", () => {
  freshJ();
  return JSON.stringify(js[0]) + js.length;
});
class G {
  get v(): number {
    gs.pop();
    return 5;
  }
}
let gs: G[] = [];
run("getter", () => {
  gs = [new G(), new G(), new G()];
  return String(gs[0].v) + gs.length;
});
run("getter push", () => {
  gs = [new G(), new G(), new G()];
  const out: number[] = [];
  out.push(gs[0].v);
  return out.join() + gs.length;
});
run("getter store", () => {
  const xs = [1, 2, 3];
  const o = { get n(): number {
    xs.pop();
    return 7;
  } };
  xs[0] = o.n;
  return xs.join();
});
run("getter push self", () => {
  const xs = [1, 2, 3];
  const o = { get n(): number {
    xs.pop();
    return 7;
  } };
  xs.push(o.n);
  return xs.join();
});
run("destructure", () => {
  gs = [new G(), new G(), new G()];
  const { v } = gs[0];
  return String(v) + gs.length;
});
run("erased", () => {
  const us: unknown[] = [];
  const o = { toString(): string {
    us.pop();
    return "u";
  } };
  us.push(o, o, o);
  return `${us[0]}` + String(us[1]) + us.length;
});
run("erased join", () => {
  const us: unknown[] = [];
  const o = { toString(): string {
    us.pop();
    return "u";
  } };
  us.push(o, o, o);
  return us.join() + us.length;
});
run("local", () => {
  const os: { toString(): string }[] = [];
  const o = { toString(): string {
    os.pop();
    return "o";
  } };
  os.push(o, o, o);
  return `${os[0]}` + os.length;
});
run("map get", () => {
  const m = new Map<string, { toString(): string }>();
  m.set("a", { toString(): string {
    m.delete("a");
    return "m";
  } });
  return `${m.get("a")}` + m.size;
});
