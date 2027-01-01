// `yield*` ends with what it delegates to: `return(v)`, `throw(e)` and the
// `finally` blocks around it, over generators, collections and unions of them.
console.log("return");
{
  function* inner(): Generator<number, number, unknown> {
    try {
      yield 1;
      return 5;
    } finally {
      console.log("inner done");
    }
  }
  function* outer(): Generator<number, number | undefined, unknown> {
    const done = yield* inner();
    console.log("done", done);
    return undefined;
  }
  function* either(): Generator<number, number | string, unknown> {
    return yield* inner();
  }
  const g = outer();
  g.next();
  console.log(g.return(undefined));
  const h = outer();
  h.next();
  console.log(h.return(7));
  console.log([...outer()]);
  const e = either();
  e.next();
  console.log(e.return("s"));
  const f = either();
  f.next();
  console.log(f.return(3));
}
console.log("throw");
{
  function* plain(): Generator<number, void, unknown> {
    yield 1;
    yield 2;
  }
  function* holds(): Generator<number, void, unknown> {
    try {
      yield* plain();
    } catch (error) {
      console.log("held", (error as Error).message);
      yield 9;
    } finally {
      console.log("last");
    }
  }
  function* lists(): Generator<number, void, unknown> {
    try {
      yield* plain();
    } catch (error) {
      console.log("held", (error as Error).message);
    }
    yield 3;
  }
  const g = plain();
  g.next();
  try {
    g.throw(new Error("in"));
  } catch (error) {
    console.log("caught", (error as Error).message);
  }
  console.log([...g], g.next().done);
  const k = holds();
  k.next();
  console.log(k.throw(new Error("x")).value, [...k]);
  const m = lists();
  m.next();
  console.log([...m]);
}
console.log("collections");
{
  function* source(kind: number): Generator<number, string, unknown> {
    yield kind;
    return "end";
  }
  function* mixed(from: number[] | Generator<number, string, unknown>): Generator<number, string | undefined, unknown> {
    try {
      const done = yield* from;
      console.log("done", done);
      return "all";
    } catch (error) {
      console.log("held", (error as Error).message);
      return "caught";
    } finally {
      console.log("last");
    }
  }
  function* letters(): Generator<string | number, void, unknown> {
    yield* "a😀";
    yield* [1, "b"] as [number, string];
    yield* new Set(["s"]);
  }
  console.log([...mixed([1, 2])], [...mixed(source(7))]);
  const a = mixed(source(1));
  a.next();
  console.log(a.throw(new Error("x")).value);
  const b = mixed(source(1));
  b.next();
  console.log(b.return("r").value, b.next().done);
  const c = mixed([1, 2]);
  c.next();
  console.log(c.return("q").value);
  console.log([...letters()]);
}
console.log("iterators");
{
  class Quiet implements Iterator<number, number, unknown> {
    private at = 0;
    constructor(private label: string) {}
    [Symbol.iterator](): Iterator<number, number, unknown> {
      return this;
    }
    next(): IteratorResult<number, number> {
      this.at += 1;
      return { value: this.at, done: false };
    }
    return(value?: number): IteratorResult<number, number> {
      console.log(this.label, "returns", value);
      return { value: value ?? -1, done: true };
    }
  }
  function* either(label: string): Generator<number, number | string, unknown> {
    try {
      return yield* new Quiet(label);
    } finally {
      console.log("either last");
    }
  }
  function* maybe(label: string): Generator<number, number | undefined, unknown> {
    return yield* new Quiet(label);
  }
  const a = either("a");
  a.next();
  console.log(a.return(3).value);
  const b = maybe("b");
  b.next();
  console.log(b.return(4).value);
}
{
  // The same union as a function's answer, one arm of a conditional each.
  function* inner(): Generator<number, string, unknown> {
    yield 1;
    return "r";
  }
  function pick(list: boolean): number[] | Generator<number, string, unknown> {
    return list ? [7, 8] : inner();
  }
  function* outer(list: boolean): Generator<number, void, unknown> {
    const done = yield* pick(list);
    console.log("done", done);
  }
  console.log([...outer(true)], [...outer(false)]);
}
