// A function nobody typed, in an object read as a record at a type parameter, is
// called through the record. Every function here has its own record type.
function one(): void {
  interface Plus { n: number; run: (x: number) => number }
  function pick<T>(v: unknown, d: T): T { return v === undefined ? d : (v as T); }
  const d: Plus = { n: 0, run: (x: number): number => -x };
  const o: any = { n: 1, run: (x: any) => x + 1 };
  const r = pick(o, d);
  r.n = 5;
  console.log("one", o.n, r.run(2), o.run(2), r.run === o.run);
}

function list(): void {
  interface Item { run: (x: number) => number }
  function add<T>(l: T[], v: unknown): void { l.push(v as T); }
  const l: Item[] = [{ run: (x: number): number => -x }];
  const o: any = { run: () => 9 };
  add(l, o);
  console.log("list", l[1].run(2));
}

function map(): void {
  interface Entry { run: (x: number) => string }
  function put<T>(m: Map<string, T>, v: unknown): void { m.set("k", v as T); }
  const m = new Map<string, Entry>([["d", { run: (x: number): string => `d${x}` }]]);
  const o: any = { run: (x: any) => "e" + x };
  put(m, o);
  console.log("map", m.get("k")?.run(2));
}

function optional(): void {
  interface Maybe { n: number; run?: (x: number) => number }
  function pick<T>(v: unknown, d: T): T { return v === undefined ? d : (v as T); }
  const d: Maybe = { n: 0 };
  const some: any = { n: 1, run: Math.abs };
  const none: any = { n: 2 };
  console.log("optional", pick(some, d).run?.(-3), pick(none, d).run?.(-3));
}

function inherited(): void {
  class Base<T> {
    run: (x: T) => string = () => "base";
  }
  class Sub extends Base<number> {
    n: number = 1;
  }
  function pick<T>(v: unknown, d: T): T { return v === undefined ? d : (v as T); }
  const s = new Sub();
  s.run = (x: number): string => `sub${x}`;
  console.log("inherited", pick<Sub>(s, new Sub()).run(2));
}

function noFunction(): void {
  interface Wrong { run: (x: number) => number }
  function pick<T>(v: unknown, d: T): T { return v === undefined ? d : (v as T); }
  const d: Wrong = { run: (x: number): number => -x };
  const o: any = { run: 7 };
  const r = pick(o, d);
  try {
    console.log("no function", r.run(2));
  } catch (e) {
    console.log("no function", e instanceof TypeError);
  }
}

one();
list();
map();
optional();
inherited();
noFunction();

export {};
