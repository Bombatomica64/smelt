// Callbacks that change the Map or Set they are called over: an entry added
// meanwhile is visited and a deleted one is not.
const run = (name: string, f: () => string): void => {
  try {
    console.log(name, f());
  } catch (e) {
    console.log(name, String(e));
  }
};
run("set of delete", () => {
  const s = new Set([1, 2, 3]);
  let o = "";
  for (const x of s) {
    o += String(x);
    s.delete(2);
  }
  return o;
});
run("set of add", () => {
  const s = new Set([1, 2]);
  let o = "";
  for (const x of s) {
    o += String(x);
    if (s.size < 5) s.add(x + 10);
  }
  return o;
});
run("set forEach delete", () => {
  const s = new Set([1, 2, 3]);
  let o = "";
  s.forEach((x) => {
    o += String(x);
    s.delete(2);
  });
  return o;
});
run("set forEach add", () => {
  const s = new Set([1, 2]);
  let o = "";
  s.forEach((x) => {
    o += String(x);
    if (s.size < 5) s.add(x + 10);
  });
  return o;
});
run("set forEach clear", () => {
  const s = new Set([1, 2]);
  let o = "";
  s.forEach((x) => {
    o += String(x);
    s.clear();
  });
  return o;
});
run("map of delete", () => {
  const m = new Map([["a", 1], ["b", 2], ["c", 3]]);
  let o = "";
  for (const [k, v] of m) {
    o += k + String(v);
    m.delete("b");
  }
  return o;
});
run("map of set", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  for (const [k, v] of m) {
    o += k + String(v);
    m.set("b", 7);
    if (m.size < 4) m.set(k + "x", 0);
  }
  return o;
});
run("map keys", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  for (const k of m.keys()) {
    o += k;
    if (m.size < 4) m.set(k + "x", 0);
  }
  return o;
});
run("map values", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  for (const v of m.values()) {
    o += String(v);
    m.set("b", 7);
  }
  return o;
});
run("map forEach delete", () => {
  const m = new Map([["a", 1], ["b", 2], ["c", 3]]);
  let o = "";
  m.forEach((v, k) => {
    o += k + String(v);
    m.delete("b");
  });
  return o;
});
run("map forEach set", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  m.forEach((v, k) => {
    o += k + String(v);
    m.set("b", 9);
    if (m.size < 4) m.set(k + "x", 0);
  });
  return o;
});
run("map forEach named", () => {
  const m = new Map([["a", 1], ["b", 2], ["c", 3]]);
  let o = "";
  const cb = (v: number, k: string): void => {
    o += k + String(v);
    m.delete("c");
  };
  m.forEach(cb);
  return o;
});
run("map forEach value", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  m.forEach((v) => {
    o += String(v);
    m.set("b", 9);
  });
  return o;
});
run("set forEach key", () => {
  const s = new Set(["a", "b"]);
  let o = "";
  s.forEach((x, k, all) => {
    o += x + k + String(all.size);
    all.delete("b");
  });
  return o;
});
run("set forEach named", () => {
  const s = new Set([1, 2]);
  let o = "";
  const cb = (x: number): void => {
    o += String(x);
    if (s.size < 4) s.add(x + 10);
  };
  s.forEach(cb);
  return o;
});
run("map forEach all", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  m.forEach((v, k, all) => {
    o += k + String(v) + String(all.size);
    all.delete("b");
  });
  return o;
});
run("map forEach early", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  m.forEach((v, k) => {
    if (v === 1) return;
    o += k;
  });
  return o;
});
run("map forEach expression", () => {
  const m = new Map([["a", 1], ["b", 2]]);
  let o = "";
  const walk = (f: (v: number, k: string) => void) => m.forEach(f);
  walk((v, k) => {
    o += k + String(v);
  });
  return o;
});
run("map forEach rest", () => {
  const m = new Map([["a", 1], ["b", 2], ["c", 3]]);
  let o = "";
  m.forEach((v, ...rest) => {
    o += String(v) + rest[0] + String(rest.length);
    m.delete("b");
    if (v === 1) m.set("d", 4);
  });
  return o;
});
run("set forEach rest", () => {
  const s = new Set([1, 2, 3]);
  let o = "";
  s.forEach((x, ...rest) => {
    o += String(x) + String(rest[0]) + String(rest.length);
    s.delete(2);
    if (x === 1) s.add(4);
  });
  return o;
});
run("forEach order", () => {
  let o = "";
  const m = new Map([["a", 1], ["b", 2]]);
  const s = new Set(["x", "y"]);
  const map = (): Map<string, number> => {
    o += "map,";
    return m;
  };
  const set = (): Set<string> => {
    o += "set,";
    return s;
  };
  const report = (): ((v: string | number) => void) => {
    o += "callback,";
    return (v) => {
      o += String(v) + ",";
    };
  };
  const erased = (): any => report();
  map().forEach(report());
  set().forEach(report());
  map().forEach(erased());
  set().forEach(erased());
  return o;
});
run("forEach any", () => {
  let o = "";
  const m = new Map([["a", 1], ["b", 2], ["c", 3]]);
  const cb: any = (v: number, k: string, all: Map<string, number>) => {
    o += k + String(v) + String(all.size);
    m.delete("b");
  };
  m.forEach(cb);
  const s = new Set([1, 2]);
  const add: any = (x: number) => {
    o += String(x);
    if (s.size < 4) s.add(x + 10);
  };
  s.forEach(add);
  return o;
});
type One = (v: number) => void;
type Two = (v: number, k: string) => void;
run("forEach union", () => {
  let o = "";
  const m = new Map([["a", 1], ["b", 2]]);
  const pick = (two: boolean): One | Two =>
    two
      ? (v: number, k: string) => {
          o += k + String(v);
        }
      : (v: number) => {
          o += String(v);
          m.delete("b");
        };
  m.forEach(pick(true));
  m.forEach(pick(false));
  return o;
});
run("forEach optional", () => {
  let o = "";
  const m = new Map([["a", 1], ["b", 2]]);
  const walk = (cb?: Two): void => {
    if (cb) m.forEach(cb);
  };
  walk();
  walk((v, k) => {
    o += k + String(v);
    m.delete("b");
  });
  return o;
});
function pick<T>(m: Map<string, T>, keep: (v: T) => boolean): T[] {
  const out: T[] = [];
  m.forEach((v: T) => {
    if (keep(v)) out.push(v);
  });
  return out;
}
run("forEach generic", () => {
  const m = new Map([["a", 1], ["b", 2], ["c", 3]]);
  const kept = pick(m, (v) => {
    m.delete("b");
    if (v === 1) m.set("d", 4);
    return v > 1;
  });
  return kept.join() + "|" + pick(m, (v) => v > 1).join();
});
