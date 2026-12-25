// A write of a property that has only a getter.
export {};
interface P {
  x: number;
  y: number;
}
interface HasP {
  p: P;
}
interface HasN {
  n: number;
}
interface HasS {
  s: string[];
}
interface HasO {
  o?: string;
}
class G {
  q: P = { x: 1, y: 2 };
  get p(): P {
    return this.q;
  }
  get n(): number {
    return 3;
  }
  get s(): string[] {
    return ["a"];
  }
  get o(): string | undefined {
    return "o";
  }
}
function tryIt(name: string, run: () => void): void {
  try {
    run();
    console.log(name, "no error");
  } catch (error) {
    console.log(name, error instanceof TypeError, (error as Error).message.startsWith("Cannot set property"));
  }
}
const g = new G();
const setP = (h: HasP): void => {
  h.p = { x: 9, y: 9 };
};
const setN = (h: HasN): void => {
  h.n = 9;
};
const setS = (h: HasS): void => {
  h.s = ["b"];
};
const setO = (h: HasO): void => {
  h.o = "b";
};
tryIt("p", () => setP(g));
console.log(g.p.x);
tryIt("n", () => setN(g));
console.log(g.n);
tryIt("s", () => setS(g));
console.log(g.s.join());
tryIt("o", () => setO(g));
console.log(g.o);
const lit: HasP = {
  get p() {
    return { x: 5, y: 5 };
  },
};
tryIt("lit", () => {
  lit.p = { x: 7, y: 7 };
});
console.log(lit.p.x);
const deep = (h: HasP): number => {
  h.p.x = 40;
  return h.p.x;
};
console.log(deep(g), g.q.x);
