// Setters that throw, and order of evaluation.
export {};
interface H {
  n: number;
}
class Strict {
  kept = 1;
  get n(): number {
    return this.kept;
  }
  set n(v: number) {
    if (v < 0) throw new RangeError("negative");
    this.kept = v;
  }
}
const put = (h: H, v: number): void => {
  h.n = v;
};
const s = new Strict();
try {
  put(s, -1);
} catch (e) {
  console.log((e as Error).name, (e as Error).message);
}
put(s, 4);
console.log(s.n);
const log: string[] = [];
const say = <T>(t: string, v: T): T => {
  log.push(t);
  return v;
};
const target = (): H => say("target", s);
target().n = say("value", 5);
target().n += say("added", 1);
console.log(log.join(), s.n, (target().n = 12), s.kept);
const lit: H = {
  get n() {
    log.push("get");
    return 1;
  },
  set n(v) {
    log.push(`set${v}`);
  },
};
log.length = 0;
lit.n++;
lit.n ||= 5;
lit.n &&= 6;
console.log(log.join());
const { n } = lit;
const copied = { ...lit };
copied.n = 3;
console.log(n, copied.n, log.join());
const f = Object.freeze({ n: 1 }) as H;
try {
  f.n = 2;
  console.log("no error");
} catch (e) {
  console.log(e instanceof TypeError);
}
