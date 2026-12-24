// Getters and setters of an object literal that throw: the error reaches the `catch` around the read or write.
interface Gauge {
  n: number;
  label?: string;
}
const attempt = (f: () => unknown): void => {
  try {
    console.log("got", f());
  } catch (e) {
    console.log(e instanceof RangeError, (e as Error).message);
  }
};
const plain: Gauge = {
  get n(): number {
    throw new RangeError("plain");
  },
};
attempt(() => plain.n);
const make = (limit: number): Gauge => ({
  get n(): number {
    if (limit > 1) throw new RangeError(`over ${limit}`);
    return limit;
  },
});
attempt(() => make(1).n);
attempt(() => make(2).n);
let stored = 0;
const both: Gauge = {
  get n(): number {
    if (stored > 5) throw new RangeError("high");
    return stored;
  },
  set n(v: number) {
    if (v < 0) throw new RangeError("low");
    stored = v;
  },
};
attempt(() => {
  both.n = 3;
  return both.n;
});
attempt(() => {
  both.n = -1;
  return both.n;
});
attempt(() => {
  both.n = 9;
  return both.n;
});
const own: Gauge & { v: number } = {
  v: 0,
  get n(): number {
    if (this.v > 0) throw new RangeError("own");
    return this.v;
  },
};
attempt(() => own.n);
own.v = 1;
attempt(() => own.n);
export {};
