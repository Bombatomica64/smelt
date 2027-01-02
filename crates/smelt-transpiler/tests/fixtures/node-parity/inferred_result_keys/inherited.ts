// A spread of an object whose type extends another, of a class instance, and of what may be no object.
interface Base {
  b: number;
  z?: string;
}
interface Sub extends Base {
  a: string;
}
const s: Sub = { b: 1, a: "a" };
const r = [1].map((t) => ({ ...s, t }));
console.log(
  JSON.stringify(r),
  r.map((x) => Object.keys(x).join()),
);
class P {
  x = 1;
  run(): number {
    return this.x;
  }
  get twice(): number {
    return this.x * 2;
  }
}
class C extends P {
  y = "y";
  private hidden = 7;
  show(): number {
    return this.hidden;
  }
}
const c = new C();
const m = [1].map((t) => ({ ...c, t }));
console.log(
  JSON.stringify(m),
  m,
  m.map((x) => Object.keys(x).join()),
);
const n = [1].map((run) => ({ ...c, run }));
console.log(JSON.stringify(n));
const o = [1].map((t) => ({ ...c, twice: 5, t }));
console.log(JSON.stringify(o));
const name = [1].length > 0 ? "n" : "";
const k = ["", "set"].map((nick) => ({
  id: name,
  ...(nick && { nick }),
  ...(nick.length > 9 && { long: true }),
  end: 1,
}));
console.log(
  JSON.stringify(k),
  k.map((x) => Object.keys(x).join()),
);
const u = ["", "set"].map((nick) => ({
  ...(nick && { nick }),
  end: 1,
  nick: "last",
}));
console.log(JSON.stringify(u));
const loose: object = { q: 1 };
const g = [1].map((t) => ({ ...loose, t }));
console.log(JSON.stringify(g));
export {};
