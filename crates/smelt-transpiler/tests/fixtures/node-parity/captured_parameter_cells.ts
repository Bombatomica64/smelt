// A parameter a closure captures is one variable, whoever writes it.
const atModule = (a: number): number => {
  const h = (b: number): number => a + b;
  a = a + 1;
  return h(0);
};

function closures(): void {
  const after = (a: number): number => { const h = (b: number): number => a; a = a + 1; return h(0); };
  const branch = (a: number): number => {
    for (let i = 0; i < 2; i++) { if (i > 0) { a++; } }
    const h = (b: number): number => a + b;
    return h(0);
  };
  const inner = (a: number): string => {
    const h = (b: number): number => { a = a + b; return a; };
    const x = h(1);
    a = a + 10;
    const y = h(1);
    return `${x} ${y} ${a}`;
  };
  console.log(atModule(5), after(5), branch(5), inner(5));
}

// The closure outlives the call, and the variable is written after it returns.
const counter = (n: number, name: string): { up: (by: number) => string; read: () => string } => ({
  up: (by: number) => { n += by; name += '!'; return name + n; },
  read: () => name + n,
});

// Defaults, destructured and rest parameters, `let`.
const defaults = (a: number, b = a + 1): string => {
  const h = (x: number): string => `${a} ${b} ${x}`;
  a = 10;
  b = 20;
  return h(0);
};
const parts = ({ n }: { n: number }, [m]: number[], ...rest: number[]): string => {
  const h = (x: number): string => `${n} ${m} ${rest.join()} ${x}`;
  n += 1;
  m = 7;
  rest = [9];
  return h(0);
};
const local = (a: number): number => { let b = a; const h = (x: number): number => b + x; b = b + 1; return h(0); };

// Closures in closures: each has a first parameter, and every one is written.
const nested = (a: number): string => {
  const one = (b: number): string => {
    const two = (c: number): string => {
      const three = (d: number): string => { a++; b += 10; c += 100; return `${a} ${b} ${c} ${d}`; };
      const first = three(0);
      a++;
      b++;
      c++;
      return `${first} | ${three(1)}`;
    };
    a++;
    const got = two(b);
    return `${got} | ${a} ${b}`;
  };
  return `${one(a)} | ${a}`;
};
// The closure between them has no parameter.
const skipped = (a: number): string => {
  const none = (): string => {
    a++;
    const f = (b: number): string => {
      const g = (): string => { a += 1; b += 10; return `${a} ${b}`; };
      b++;
      return g() + ' ' + g();
    };
    return f(100);
  };
  return none() + ' ' + a;
};

// Methods of a class without shared objects, and of one that has them.
class Plain {
  base = 1;
  method(a: number): number { const h = (): number => a; a = a + 1; return h(); }
  static made(a: number): number { const h = (): number => a; a = a + 2; return h(); }
  async later(a: number): Promise<number> { const h = (): number => a; a = a + 3; await null; a++; return h(); }
  *steps(a: number): Generator<number> { const h = (): number => a; a = a + 4; yield h(); a++; yield h(); }
}
class Held {
  seen = 0;
  constructor(a: number) { const h = (): number => a; a = a + 5; this.seen = h(); }
  method(a: number): number { const h = (): number => { this.seen++; return a + this.seen; }; a = a + 1; return h(); }
}

closures();
const c = counter(1, 'n');
console.log(c.up(2), c.read(), c.up(3), c.read());
console.log(defaults(1), parts({ n: 1 }, [2], 3, 4), local(5));
console.log(nested(1));
console.log(skipped(1));
const plain = new Plain();
console.log(plain.method(5), Plain.made(5), [...plain.steps(5)].join());
const held = new Held(5);
const other = held;
console.log(held.seen, held.method(5), other.seen);
plain.later(5).then((n) => console.log(n));
