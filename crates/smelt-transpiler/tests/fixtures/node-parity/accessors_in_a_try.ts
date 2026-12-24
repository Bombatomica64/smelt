// Accessors that throw, caught where they are used, and who the error names.
export {};
interface HasN {
  n: number;
}
interface HasM {
  m?: number;
}
class Base {
  get n(): number {
    return 3;
  }
  get m(): number | undefined {
    return 1;
  }
}
class Sub extends Base {
  extra = 1;
}
class Over extends Base {
  get n(): number {
    return 4;
  }
}
class Below extends Over {}
class Angry {
  get n(): number {
    throw new RangeError("no reading");
  }
  set n(v: number) {
    throw new RangeError(`no writing ${v}`);
  }
}
const make = (sub: boolean): Base => (sub ? new Sub() : new Base());
function write(h: HasN, v: number): string {
  try {
    h.n = v;
    return "written";
  } catch (error) {
    return error instanceof TypeError
      ? error.message
      : (error as Error).name + " " + (error as Error).message;
  }
}
function read(h: HasN): string {
  let out = 0;
  try {
    out = h.n;
  } catch (error) {
    return (error as Error).message;
  }
  return String(out);
}
function test(h: HasN): string {
  try {
    if (h.n > 2) {
      return "big";
    }
    return "small";
  } catch (error) {
    return (error as Error).message;
  }
}
function optional(h: HasM | undefined): string {
  try {
    h!.m = 2;
    return "written";
  } catch (error) {
    return (error as Error).message;
  }
}
function finish(h: HasN): string {
  const log: string[] = [];
  try {
    h.n = 1;
    log.push("after");
  } catch {
    log.push("caught");
  } finally {
    log.push("finally");
  }
  return log.join();
}
console.log(write(make(false), 1));
console.log(write(make(true), 1));
const over = (below: boolean): Base => (below ? new Below() : new Over());
console.log(write(over(true), 1), read(over(false)));
console.log(write(new Angry(), 7));
console.log(write({ n: 1 }, 7));
console.log(
  write(
    {
      get n() {
        return 1;
      },
    },
    7,
  ),
);
console.log(read(make(true)), read(new Angry()), read({ n: 5 }));
console.log(test(make(true)), test(new Angry()), test({ n: 1 }));
console.log(optional(make(false)), optional({}));
console.log(finish(new Angry()), finish({ n: 0 }), finish(new Base()));
try {
  new Angry().n = 1;
} catch (error) {
  console.log((error as Error).message);
}
const h: HasN = new Angry();
try {
  h.n += 1;
} catch (error) {
  console.log((error as Error).message);
}
try {
  const { n } = h;
  console.log(n);
} catch (error) {
  console.log((error as Error).message);
}
try {
  console.log({ ...h }.n);
} catch (error) {
  console.log((error as Error).message);
}
