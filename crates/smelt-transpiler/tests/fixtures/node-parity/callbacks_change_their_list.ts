// Callbacks that change the list they are called over: each array method reads
// the length once, an element when its turn comes, and skips a removed index
// (`find` and its kin read it as undefined).
const run = (name: string, f: () => string): void => {
  try {
    console.log(name, f());
  } catch (e) {
    console.log(name, String(e));
  }
};
const seen = (visit: (note: (x: number, i: number) => void) => string): string => {
  let s = "";
  const r = visit((x, i) => {
    s += String(x) + "@" + String(i) + ",";
  });
  return r + " | " + s;
};
run("map pop", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  const r = xs.map((x, i) => {
    n(x, i);
    if (i === 0) {
      xs.pop();
    }
    return x * 2;
  });
  return r.length + ":" + xs.join();
}));
run("map push", () => seen((n) => {
  const xs = [1, 2];
  return xs.map((x, i) => {
    n(x, i);
    xs.push(9);
    return x * 2;
  }).join() + ":" + xs.join();
}));
run("map store", () => seen((n) => {
  const xs = [1, 2, 3];
  return xs.map((x, i) => {
    n(x, i);
    xs[2] = 7;
    return x * 2;
  }).join();
}));
run("map shift", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return xs.map((x, i) => {
    n(x, i);
    xs.shift();
    return x;
  }).slice(0, 2).join();
}));
run("map arr", () => seen((n) => {
  const xs = [1, 2, 3];
  return xs.map((x, i, all) => {
    n(x, i);
    all[2] = 8;
    return x;
  }).join() + xs.join();
}));
run("filter pop", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return xs.filter((x, i) => {
    n(x, i);
    xs.pop();
    return true;
  }).join();
}));
run("filter push", () => seen((n) => {
  const xs = [1, 2];
  return xs.filter((x, i) => {
    n(x, i);
    xs.push(5);
    return true;
  }).join();
}));
run("filter store own", () => {
  const xs = [1, 2, 3];
  return xs.filter((x, i) => {
    xs[i] = 0;
    return x > 1;
  }).join();
});
run("some", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.some((x, i) => {
    n(x, i);
    xs.pop();
    return x === 3;
  }));
}));
run("every", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.every((x, i) => {
    n(x, i);
    xs.length = 2;
    return x < 3;
  }));
}));
run("every push", () => seen((n) => {
  const xs = [1, 2];
  return String(xs.every((x, i) => {
    n(x, i);
    xs.push(50);
    return x < 3;
  }));
}));
run("reduce", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.reduce((a, x, i) => {
    n(x, i);
    if (i === 1) xs.length = 3;
    return a + x;
  }, 0));
}));
run("reduce first", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.reduce((a, x, i) => {
    n(x, i);
    xs.pop();
    return a + x;
  }));
}));
run("reduceRight", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.reduceRight((a, x, i) => {
    n(x, i);
    if (i === 3) xs.length = 2;
    return a + x;
  }, 0));
}));
run("reduceRight first", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.reduceRight((a, x, i) => {
    n(x, i);
    xs[0] = 100;
    return a + x;
  }));
}));
run("find", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.find((x, i) => {
    n(x, i);
    xs[3] = 7;
    return x === 7;
  }));
}));
run("findIndex", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.findIndex((x, i) => {
    n(x, i);
    xs.push(7);
    return x === 7;
  }));
}));
run("findLast", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.findLast((x, i) => {
    n(x, i);
    xs[0] = 9;
    return x === 9;
  }));
}));
run("findLastIndex", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  return String(xs.findLastIndex((x, i) => {
    n(x, i);
    xs[0] = 9;
    return x === 9;
  }));
}));
run("flatMap", () => seen((n) => {
  const xs = [1, 2, 3];
  return xs.flatMap((x, i) => {
    n(x, i);
    if (i === 0) xs.pop();
    return [x, x];
  }).join();
}));
run("forEach pop", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  xs.forEach((x, i) => {
    n(x, i);
    xs.pop();
  });
  return "";
}));
run("forEach push", () => seen((n) => {
  const xs = [1, 2];
  xs.forEach((x, i) => {
    n(x, i);
    if (xs.length < 9) xs.push(5);
  });
  return xs.join();
}));
run("forEach named", () => seen((n) => {
  const xs = [1, 2, 3, 4];
  const cb = (x: number, i: number): void => {
    n(x, i);
    xs.pop();
  };
  xs.forEach(cb);
  return xs.join();
}));
run("sort", () => {
  const xs = [3, 1, 2];
  xs.sort((a, b) => {
    xs[0] = 9;
    return a - b;
  });
  return xs.join();
});
run("sort push", () => {
  const xs = [3, 1];
  xs.sort((a, b) => {
    xs.push(7);
    return a - b;
  });
  return xs.join();
});
run("toSorted", () => {
  const xs = [3, 1, 2];
  const r = xs.toSorted((a, b) => {
    xs.pop();
    return a - b;
  });
  return r.join() + ":" + xs.join();
});
run("from mapper", () => seen((n) => {
  const xs = [1, 2, 3];
  return Array.from(xs, (x, i) => {
    n(x, i);
    if (xs.length < 6) xs.push(x * 10);
    return x;
  }).join();
}));
run("from pop", () => seen((n) => {
  const xs = [1, 2, 3];
  return Array.from(xs, (x, i) => {
    n(x, i);
    xs.pop();
    return x;
  }).join();
}));
run("for of push", () => {
  const xs = [1, 2];
  let s = "";
  for (const x of xs) {
    s += String(x);
    if (xs.length < 5) xs.push(x + 5);
  }
  return s;
});
run("for of shift", () => {
  const xs = [1, 2, 3, 4];
  let s = "";
  for (const x of xs) {
    s += String(x);
    xs.shift();
  }
  return s;
});
run("entries", () => {
  const xs = [1, 2];
  let s = "";
  for (const [i, x] of xs.entries()) {
    s += String(i) + String(x);
    if (xs.length < 4) xs.push(8);
  }
  return s;
});
class Bag {
  items: number[] = [1, 2, 3];
  log = "";
  note(x: number): number {
    this.log += String(x);
    this.items.pop();
    return x;
  }
  all(): string {
    return this.items.map((x) => this.note(x)).length + this.log;
  }
  pick(): string {
    return String(this.items.filter((x) => this.note(x) > 0).length) + this.log;
  }
}
run("field map", () => new Bag().all());
run("field filter", () => new Bag().pick());
const shared: number[] = [1, 2, 3, 4];
function cut(x: number): boolean {
  shared.pop();
  return x > 0;
}
run("module filter", () => shared.filter(cut).join() + ":" + shared.join());
function through(xs: number[], f: (x: number) => number): number[] {
  return xs.map(f);
}
run("param", () => {
  const xs = [1, 2, 3];
  return String(through(xs, (x) => {
    xs.pop();
    return x;
  }).filter((x) => x !== undefined).length);
});
run("nested", () => {
  const xss = [[1, 2], [3], [4]];
  let s = "";
  xss.map((xs) => xs.map((x) => {
    s += String(x);
    xss.pop();
    xs.push(1);
    return x;
  }));
  return s;
});
interface P { n: number }
run("records", () => {
  const ps: P[] = [{ n: 1 }, { n: 2 }, { n: 3 }];
  const r = ps.filter((p) => {
    ps.pop();
    p.n += 1;
    return true;
  });
  return r.map((p) => p.n).join() + ps.length;
});
run("captured", () => {
  let xs = [1, 2, 3];
  const r = xs.map((x) => {
    xs = [9];
    return x;
  });
  return r.join() + xs.join();
});
run("join last", () => {
  const xs = [1, 2, 3];
  const r: number[] = [];
  xs.map((x) => r.push(x));
  return r.join();
});
type Slot = number | undefined;
run("find gone", () => {
  const xs: Slot[] = [1, 2, 3];
  let s = "";
  const r = xs.find((x, i) => {
    s += String(x) + String(i);
    xs.pop();
    return x === undefined;
  });
  return String(r) + s;
});
run("findIndex gone", () => {
  const xs: Slot[] = [1, 2, 3];
  let s = "";
  const r = xs.findIndex((x, i) => {
    s += String(x) + String(i);
    xs.pop();
    return x === undefined;
  });
  return String(r) + s;
});
run("findLast gone", () => {
  const xs: Slot[] = [1, 2, 3];
  let s = "";
  const r = xs.findLast((x, i) => {
    s += String(x) + String(i);
    xs.length = 0;
    return false;
  });
  return String(r) + s;
});
run("keys", () => {
  const xs = [1, 2];
  let s = "";
  for (const i of xs.keys()) {
    s += String(i);
    if (xs.length < 4) xs.push(8);
  }
  return s;
});
run("values", () => {
  const xs = [1, 2, 3, 4];
  let s = "";
  for (const x of xs.values()) {
    s += String(x);
    xs.pop();
  }
  return s;
});
run("forEach rest", () => {
  const xs = [1, 2, 3];
  let s = "";
  xs.forEach((x, ...rest) => {
    s += String(x) + String(rest.length);
    xs.pop();
  });
  return s;
});
run("forEach arr", () => {
  let total = 0;
  [1, 2, 3].forEach((x, i, all) => {
    total += x * all.length + i;
    all.pop();
  });
  let xs = [4, 5];
  xs.forEach((x, i, all) => {
    total += x * all.length + i;
    all.push(9);
    xs = [];
  });
  return `${total},${xs.length}`;
});
run("forEach arr once", () => {
  let o = "";
  const list = (): number[] => {
    o += "list,";
    return [1, 2];
  };
  list().forEach((x, i, [first, second]) => {
    o += `${x}${i}${first}${second},`;
  });
  return o;
});
run("forEach arr nested", () => {
  let o = "";
  [[1, 2], [3]].forEach((row, i, rows) => {
    row.forEach((x, j, all) => {
      o += `${x}${i}${j}${rows.length}${all.length},`;
    });
    rows.pop();
  });
  return o;
});
interface Shorter {
  readonly less: number;
}
class Holder {
  items: number[] = [1, 2, 3, 4];
  get less(): number {
    return this.items.length;
  }
}
class Popping extends Holder {
  get less(): number {
    this.items.pop();
    return this.items.length;
  }
}
function lessBy(xs: number[], from: Shorter): string {
  return xs.map((x) => x + from.less).join();
}
function lessByBase(xs: number[], from: Holder): string {
  return xs.map((x) => x + from.less).join();
}
run("getter behind an interface", () => {
  const h = new Popping();
  return lessBy(h.items, h) + ":" + h.items.join();
});
run("getter of a subclass", () => {
  const h = new Popping();
  return lessByBase(h.items, h) + ":" + h.items.join();
});
run("getter of a literal", () => {
  const xs = [1, 2, 3, 4];
  const o = {
    get less(): number {
      xs.pop();
      return xs.length;
    },
  };
  return xs.map((x) => x + o.less).join() + ":" + xs.join();
});
run("getter of an erased record", () => {
  const xs = [1, 2, 3, 4];
  const o: Record<string, unknown> = {
    get less(): number {
      xs.pop();
      return xs.length;
    },
  };
  return xs.map((x) => `${x}${String(o["less"])}`).join() + ":" + xs.join();
});
run("getter of an erased record by a computed name", () => {
  const xs = [1, 2, 3, 4];
  const o: Record<string, unknown> = {
    get less(): number {
      xs.pop();
      return xs.length;
    },
  };
  const key = ["less"].join();
  return xs.map((x) => x + Number(o[key])).join() + ":" + xs.join();
});
