// The values handed to `next(v)` and `return(v)` of a generator reached through `any`, and the one its last step holds.
{
  function* zero(): Generator<number, number, number> {
    try {
      yield 1;
    } finally {
      return 0;
    }
  }
  const a: any = zero();
  a.next();
  console.log(JSON.stringify(a.return(5)));
  function* plain(): Generator<number, number, number> {
    yield 1;
    return 2;
  }
  const b: any = plain();
  b.next();
  console.log(JSON.stringify(b.return(5)), JSON.stringify(b.next()));
  function* empty(): Generator<string, string, string> {
    try {
      yield "x";
    } finally {
      return "";
    }
  }
  const c: any = empty();
  c.next();
  console.log(JSON.stringify(c.return("given")));
  interface P {
    n: number;
  }
  function* obj(): Generator<number, void, P> {
    const p = yield 1;
    console.log(p.n);
    const q = yield 2;
    console.log(q.n);
  }
  const d: any = obj();
  d.next();
  d.next({ n: 7 });
  d.next({ n: 8 });
  function* lst(): Generator<number, void, number[]> {
    const p = yield 1;
    console.log(p.length);
  }
  const e: any = lst();
  e.next();
  e.next([1, 2, 3]);
}

{
  function* zero(): Generator<number, number, number> {
    try {
      yield 1;
    } finally {
      return 0;
    }
  }
  const a: any = zero();
  a.next();
  console.log(JSON.stringify(a.return(5)));
  const a2: any = zero();
  a2.next();
  console.log(JSON.stringify(a2.return()));
  const a3: any = zero();
  console.log(JSON.stringify(a3.return(4)), JSON.stringify(a3.return(6)), JSON.stringify(a3.next()));
  function* plain(): Generator<number, number, number> {
    yield 1;
    return 2;
  }
  const b: any = plain();
  b.next();
  console.log(JSON.stringify(b.return(5)), JSON.stringify(b.next()));
  const b2: any = plain();
  b2.next();
  console.log(b2.next(), b2.next(), b2.return(3));
  function* empty(): Generator<string, string, string> {
    try {
      yield "x";
    } finally {
      return "";
    }
  }
  const c: any = empty();
  c.next();
  console.log(JSON.stringify(c.return("given")));
  interface P {
    n: number;
  }
  function* obj(): Generator<number, void, P> {
    const p = yield 1;
    console.log(p.n);
    p.n += 1;
    const q = yield 2;
    console.log(q.n);
  }
  const sentObj = { n: 7 };
  const d: any = obj();
  d.next();
  d.next(sentObj);
  d.next({ n: 8 });
  function* lst(): Generator<number, void, number[]> {
    const p = yield 1;
    console.log(p.length);
    p.push(9);
    yield 2;
  }
  const sentList = [1, 2, 3];
  const e: any = lst();
  e.next();
  e.next(sentList);
  console.log(sentList.length);
  function* bare(): Generator<number, void, unknown> {
    try {
      yield 1;
    } finally {
      console.log("bare done");
    }
  }
  const f: any = bare();
  f.next();
  console.log(f.return(5), f.next());
  function* voidFinally(): Generator<number, void, unknown> {
    try {
      yield 1;
    } finally {
      return;
    }
  }
  const g: any = voidFinally();
  g.next();
  console.log(g.return(5));
  function* slow(): Generator<number, number, unknown> {
    try {
      yield 1;
    } finally {
      yield 2;
    }
    return 3;
  }
  const h: any = slow();
  h.next();
  console.log(h.return(5), h.next(), h.next());
  function* slowOwn(): Generator<number, number, unknown> {
    try {
      yield 1;
    } finally {
      yield 2;
      return 0;
    }
  }
  const h2: any = slowOwn();
  h2.next();
  console.log(h2.return(5), h2.next(), h2.next());
  function* outer(): Generator<number, number, number> {
    const r = yield* zero();
    return r + 100;
  }
  const i: any = outer();
  i.next();
  console.log(i.return(5));
  function* outerPlain(): Generator<number, number, number> {
    const r = yield* plain();
    return r + 100;
  }
  const j: any = outerPlain();
  j.next();
  console.log(j.return(5), j.next());
  function* outerSlow(): Generator<number, number, unknown> {
    const r = yield* slowOwn();
    return r;
  }
  const j2: any = outerSlow();
  j2.next();
  console.log(j2.return(5), j2.next());
  function* give(): Generator<number, P, string | undefined> {
    const s = yield 1;
    console.log("got", s);
    return { n: s === undefined ? 0 : s.length };
  }
  const k: any = give();
  k.next();
  console.log(k.next(), k.next("x"));
  const k2: any = give();
  k2.next();
  const back = { n: 40 };
  const answered = k2.return(back);
  console.log(answered, answered.value === back);
  const k3: any = give();
  k3.next();
  console.log(k3.next("abc"));
  function* nested(): Generator<number, number, number> {
    try {
      try {
        yield 1;
      } finally {
        console.log("inner");
      }
    } finally {
      return 9;
    }
  }
  const l: any = nested();
  l.next();
  console.log(l.return(5));
  const m: any = [plain(), zero()];
  m[0].next();
  m[1].next();
  console.log(m[0].return(8), m[1].return(8));
  class Feed {
    *items(): Generator<string, boolean, P[]> {
      const got = yield "a";
      console.log(got.map((x) => x.n));
      return false;
    }
  }
  const o: any = new Feed().items();
  o.next();
  console.log(o.next([{ n: 1 }, { n: 2 }]));
  function* echo<T>(first: T): Generator<T, T, T> {
    let last = first;
    while (true) {
      last = yield last;
    }
  }
  const p: any = echo<P>({ n: 1 });
  p.next();
  console.log(p.next({ n: 2 }), p.return({ n: 3 }));
  const q: any = echo("s");
  q.next();
  console.log(q.next("t"), q.return("u"));
}

{
  interface P {
    n: number;
  }
  async function* feed(): AsyncGenerator<number, string, P[]> {
    const got = yield 1;
    console.log(got.length, got[0].n);
    const more = yield 2;
    return `end${more.length}`;
  }
  async function run(): Promise<void> {
    const a: any = feed();
    console.log(await a.next());
    console.log(await a.next([{ n: 5 }]));
    console.log(await a.next([]));
  }
  function* typed(): Generator<number, string, number> {
    try {
      const x = yield 1;
      console.log(x);
    } finally {
      console.log("fin");
    }
    return "own";
  }
  const t = typed();
  t.next();
  console.log(t.return("given"));
  const u = typed();
  u.next();
  console.log(u.next(4));
  const f: any = function* (): Generator<number, number, number[]> {
    try {
      const xs = yield 1;
      yield xs.length;
    } finally {
      yield -1;
    }
    return 0;
  };
  const g = f();
  g.next();
  console.log(g.next([1, 2]), g.return(), g.next());
  const w: any = {
    *walk(): Generator<string, void, string> {
      const s = yield "a";
      console.log(s);
    },
  };
  const x = w.walk();
  x.next();
  console.log(x.next("sent"));
  class Box {
    *[Symbol.iterator](): Generator<number, void, unknown> {
      try {
        yield 1;
        yield 2;
      } finally {
        console.log("closed");
      }
    }
  }
  const b: any = new Box();
  const c = b[Symbol.iterator]();
  console.log(c.next(), c.return("bye"), c.return("again"));
  run();
}
