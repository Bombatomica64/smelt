class P {
  d: string;
  constructor(a: string, b: number | null = 2, ...r: string[]) {
    this.d = `${a} ${b} ${r.length}`;
  }
}
console.log(
  new P("a").d,
  new P("a", undefined).d,
  new P("a", null).d,
  new P("a", 1, "x", "y").d,
  P.length,
);
const xs = ["q", "w"];
console.log(new P("a", undefined, ...xs).d);
const tup: [string, number] = ["t", 5];
console.log(new P(...tup).d);
class Q extends P {
  constructor(...a: [string, number?]) {
    super(...a);
  }
}
console.log(new Q("z").d, new Q("z", undefined).d, new Q("z", 4).d, Q.length);
class R extends P {}
console.log(new R("z").d, new R("z", undefined, "k").d, R.length);
const mk = (K: new (a: string, b?: number | null) => P) =>
  [new K("m").d, new K("m", undefined).d].join("/");
console.log(mk(P), mk(R));
export {};
