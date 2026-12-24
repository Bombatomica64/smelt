// A function that writes a variable of its caller, called with that variable:
// the argument is the value the variable had when the call started.
function run(label: string, f: () => string): void {
  try {
    console.log(label, f());
  } catch (error) {
    console.log(label, String(error));
  }
}
function apply<T>(value: T, f: (value: T) => T): T {
  return f(value);
}
interface Point {
  x: number;
  label: string;
}
class State {
  name: string;
  step: () => void;
  constructor(name: string, step: () => void) {
    this.name = name;
    this.step = step;
  }
  go(): string {
    this.step();
    return this.name;
  }
  after(count: number): string {
    this.step();
    return this.name + String(count);
  }
  get shown(): string {
    this.step();
    return this.name + "!";
  }
}
const idle = (): void => {};

run("number", () => {
  let n = 1;
  const f = (x: number): number => {
    n = 5;
    return x;
  };
  return `${f(n)},${n}`;
});
run("string", () => {
  let s = "a";
  const f = (x: string): string => {
    s += x;
    return s;
  };
  return `${f(s)},${s}`;
});
run("twice", () => {
  let n = 1;
  const f = (x: number, y: number): number => {
    n = 5;
    return x + y;
  };
  return `${f(n, n)},${n}`;
});
run("handed on", () => {
  let n = 1;
  const last = apply(n, (x) => {
    n = x + 1;
    return n;
  });
  return `${last},${n}`;
});
run("operand", () => {
  let n = 1;
  const f = (): number => {
    n = 5;
    return 10;
  };
  const sum = n + f();
  return `${sum},${n}`;
});
run("object", () => {
  let p: Point = { x: 1, label: "a" };
  const f = (q: Point): string => {
    p = { x: 2, label: "b" };
    return q.label;
  };
  return f(p) + p.label;
});
run("field", () => {
  let p: Point = { x: 1, label: "a" };
  const f = (q: string): string => {
    p = { x: 2, label: "b" };
    return q;
  };
  return f(p.label) + p.label;
});
run("field written", () => {
  const p: Point = { x: 1, label: "a" };
  const f = (q: string): string => {
    p.label = "c";
    return q;
  };
  return f(p.label) + p.label;
});
run("list", () => {
  let xs = [1, 2];
  const f = (ys: number[]): number => {
    xs = [9];
    return ys.length;
  };
  return `${f(xs)},${xs.join()}`;
});
run("element", () => {
  let xs = [1, 2];
  const f = (y: number): number => {
    xs = [9];
    return y;
  };
  return `${f(xs[1])},${xs.join()}`;
});
run("map", () => {
  const m = new Map([["a", 1]]);
  const f = (given: Map<string, number>): number => {
    m.set("b", 2);
    return given.size;
  };
  return `${f(m)},${m.size}`;
});
run("set", () => {
  const s = new Set([1]);
  const f = (given: Set<number>): number => {
    s.clear();
    return given.size;
  };
  return `${f(s)},${s.size}`;
});
run("record", () => {
  const r: Record<string, number> = { a: 1 };
  const f = (given: Record<string, number>): number => {
    delete r["a"];
    return Object.keys(given).length;
  };
  return `${f(r)},${Object.keys(r).length}`;
});
run("method", () => {
  let state = new State("a", idle);
  state.step = () => {
    state = new State("b", idle);
  };
  return state.go() + state.name;
});
run("method argument", () => {
  let n = 1;
  const state = new State("a", () => {
    n = 5;
  });
  return state.after(n) + String(n);
});
run("getter", () => {
  let state = new State("a", idle);
  state.step = () => {
    state = new State("b", idle);
  };
  return state.shown + state.name;
});
run("called", () => {
  let f = (): string => "none";
  f = () => {
    f = () => "second";
    return "first";
  };
  return f() + f();
});
run("optional", () => {
  let n: number | undefined = 1;
  const f = (x: number | undefined): string => {
    n = undefined;
    return String(x);
  };
  return f(n) + String(n);
});
run("nested", () => {
  let n = 1;
  const outer = (): string => {
    const inner = (x: number): string => {
      n++;
      return String(x);
    };
    return inner(n) + inner(n);
  };
  return outer() + String(n);
});
class Shown {
  name: string;
  step: () => void;
  constructor(name: string, step: () => void) {
    this.name = name;
    this.step = step;
  }
  get shown(): string {
    this.step();
    return this.name + "!";
  }
}
run("getter", () => {
  let state = new Shown("a", () => {});
  state.step = () => {
    state = new Shown("b", () => {});
  };
  return state.shown + state.name;
});
class Counter {
  private seen = 0;
  get count(): number {
    return this.seen;
  }
  get next(): number {
    this.seen += 1;
    return this.seen;
  }
  inc(): number {
    this.seen += 1;
    return this.seen;
  }
}
const pair = (a: number, b: number): string => `${a}/${b}`;
run("getter operands", () => {
  const c = new Counter();
  const first = pair(c.count, c.inc()) + " " + pair(c.next, c.count) + " " + pair(c.count, c.next);
  return `${first} ${c.count + c.inc() + c.count} ${c.count > 100 && c.next > 0} ${c.count}`;
});
const later = async (): Promise<string> => {
  let n = 1;
  const f = async (x: number): Promise<number> => {
    n = 4;
    await null;
    return x;
  };
  return `${await f(n)},${n}`;
};
later().then((text) => console.log("async", text));
