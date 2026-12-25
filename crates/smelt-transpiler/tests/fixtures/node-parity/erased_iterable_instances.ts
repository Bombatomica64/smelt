// An untyped value is iterated through its own `[Symbol.iterator]`, and one that is not iterable throws.
{
  class Sym {
    v = 2;
    *[Symbol.iterator](): Generator<number> {
      for (let i = 0; i < this.v; i++) yield i;
    }
  }
  class Sub extends Sym {
    w = 1;
  }
  class Plain {
    private xs = ["a", "b"];
    [Symbol.iterator](): Iterator<string> {
      return this.xs[Symbol.iterator]();
    }
  }
  class Hand {
    [Symbol.iterator](): Iterator<number> {
      let n = 0;
      return { next: () => (n < 3 ? { value: n++, done: false } : { value: undefined, done: true }) };
    }
  }
  const s: any = new Sym();
  const u: any = new Sub();
  const p: any = new Plain();
  const h: any = new Hand();
  console.log([...s].join(), [...u].join(), [...p].join(), [...h].join());
  s.v = 4;
  console.log([...s].join(), Array.from(s).join());
  for (const x of h) console.log("of", x);
  const [a, b] = u;
  console.log(a, b);
  console.log(new Set(s).size, Math.max(...s));
  const f = (...xs: any[]): number => xs.length;
  console.log(f(...s));
  const own: any = {
    *[Symbol.iterator]() {
      yield 7;
    },
  };
  console.log([...own].join());
  const m = new Map<string, number>(Object.entries({ q: 1 }));
  const e: any = m;
  console.log([...e].join());
}

{
  const n: any = { a: 1 };
  try {
    console.log([...n].length);
  } catch (e) {
    console.log(e instanceof TypeError);
  }
  class Bad {
    *[Symbol.iterator](): Generator<number> {
      yield 1;
      throw new Error("mid");
    }
  }
  const b: any = new Bad();
  try {
    console.log([...b].length);
  } catch (e) {
    console.log((e as Error).message);
  }
  class Bad2 {
    [Symbol.iterator](): Iterator<number> {
      throw new Error("start");
    }
  }
  const c: any = new Bad2();
  try {
    console.log([...c].length);
  } catch (e) {
    console.log((e as Error).message);
  }
  const five: any = 5;
  try {
    console.log([...five].length);
  } catch (e) {
    console.log(e instanceof TypeError);
  }
}
