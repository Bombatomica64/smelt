// `name` is listed where the first class that defines it does so.
class A1 extends Error {
  a = 1;
}
class A2 extends A1 {
  b = 2;
  constructor() {
    super("m");
    this.name = "A2";
  }
  c = 3;
}
class A3 extends A2 {
  d = 4;
  override name = "A3";
  e = 5;
}
class B1 extends Error {
  b = 1;
  override name = "B1";
  c = 2;
}
class B2 extends B1 {
  d = 3;
  constructor() {
    super("q");
    this.name = "B2";
  }
}
class C1 extends TypeError {
  readonly status: number;
  constructor(m: string, status: number) {
    super(m);
    this.status = status;
    this.name = "C1";
  }
}
class C2 extends C1 {
  extra = "x";
}
const set = new A1("o");
set.name = "late";
const all: any[] = [new A2(), new A3(), new B1("n"), new B2(), new C1("s", 4), new C2("s", 5), set];
for (const e of all) {
  const seen: string[] = [];
  for (const k in e) seen.push(k);
  console.log(Object.keys(e).join(), JSON.stringify(e), seen.join(), Object.entries({ ...e }).join("|"));
}
const t = new C2("typed", 6);
console.log(Object.keys(t).join(), JSON.stringify(t), Object.values(t).join());
