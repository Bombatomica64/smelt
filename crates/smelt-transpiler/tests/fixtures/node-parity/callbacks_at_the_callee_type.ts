// A generic function hands its callbacks to functions that hold them untyped:
// each crosses at the callee's own parameter type, and stays the same function.
class An {
  n: number;
  constructor(n: number) {
    this.n = n;
  }
  grow(): void {
    this.n++;
  }
}
class Dog extends An {
  bark(): string {
    return "w" + this.n;
  }
}
type Ctx<D extends An> = (value: number | string) => D;
interface Opts<D extends An = An> {
  in?: Ctx<D> | undefined;
}

const seen: unknown[] = [];
let calls = 0;

function make<D extends An>(k: number | D, cf: Ctx<D> | number | D): D {
  if (typeof cf === "function") return cf(k as number);
  return cf as D;
}
function toA<A extends An, D extends An = A>(arg: A | number, context?: Ctx<D> | undefined): D {
  seen.push(context);
  return make((context || arg) as any, arg as any) as D;
}
function toB<D extends An>(arg: number, context?: Ctx<D> | undefined): D {
  seen.push(context);
  return (context as any)(arg) as D;
}
function endA<D extends An>(date: number, options: Opts<D>): D {
  const d = toB(date, options.in);
  d.grow();
  return d;
}
function endLiteral<D extends An>(date: number, options: Opts<D>): D {
  const d = toB(date, options.in);
  d.grow();
  return d;
}
function endDefault<D extends An>(date: D, options: Opts<D>): D {
  const d = toA(date, options.in);
  d.grow();
  return d;
}
function endC<D extends An>(date: number, f: Ctx<D>): D {
  const d = toB(date, f);
  d.grow();
  return d;
}

// The callback answers a list.
function many<D extends An>(k: number, all?: (x: number) => D[]): D[] {
  seen.push(all);
  return (all as any)(k) as D[];
}
interface Lots<D extends An> {
  all?: (x: number) => D[];
}
function endMany<D extends An>(k: number, lots: Lots<D>): D {
  const found = many(k, lots.all);
  found[0].grow();
  return found[0];
}

// The callback takes and gives an optional value.
function maybe<D extends An>(k: number, find?: ((x?: number) => D | undefined) | null): D | undefined {
  seen.push(find);
  return (find as any)(k) as D | undefined;
}
interface Finder<D extends An> {
  find?: ((x?: number) => D | undefined) | null;
}
function endMaybe<D extends An>(k: number, finder: Finder<D>): D | undefined {
  const found = maybe(k, finder.find);
  if (found !== undefined) found.grow();
  return found;
}

// The same with a `Date`.
type DateCtx<D extends Date> = (value: number | string) => D;
interface DateOpts<D extends Date = Date> {
  in?: DateCtx<D> | undefined;
}
function toDate<A extends Date, D extends Date = A>(arg: A | number | string, context?: DateCtx<D> | undefined): D {
  seen.push(context);
  if (typeof context === "function") return context(arg as any);
  return new Date(arg as any) as D;
}
function endOfHour<R extends Date = Date>(date: Date | number | string, options?: DateOpts<R> | undefined): R {
  const _date = toDate(date as any, options?.in) as R;
  _date.setUTCMinutes(59, 59, 999);
  return _date;
}

function endOfMinute<R extends Date = Date>(date: Date | number | string, options: DateOpts<R>): R {
  const _date = toDate(date as any, options.in) as R;
  _date.setUTCSeconds(59, 999);
  return _date;
}

const mk = (v: number | string): Dog => {
  calls++;
  return new Dog(v as number);
};
const pack = (x: number): Dog[] => {
  calls++;
  return [new Dog(x), new Dog(x + 1)];
};
const find = (x?: number): Dog | undefined => {
  calls++;
  return x === undefined || x > 5 ? undefined : new Dog(x);
};
const stamp = (v: number | string): Date => {
  calls++;
  return new Date(v);
};

const opts: Opts<Dog> = { in: mk };
const lots: Lots<Dog> = { all: pack };
const finder: Finder<Dog> = { find };
const dates: DateOpts<Date> = { in: stamp };

console.log(endA(3, opts).bark(), endC(4, mk).bark(), endLiteral(5, { in: mk }).bark(), calls);
console.log(seen.map((f) => f === mk), seen[0] === seen[1]);
seen.length = 0;
console.log(endMany(6, lots).bark(), endMany(7, lots).n, calls, seen[0] === pack, seen[0] === seen[1]);
seen.length = 0;
console.log(endMaybe(2, finder)?.bark(), endMaybe(9, finder)?.bark(), calls, seen[0] === find, seen[1] === seen[0]);
seen.length = 0;
console.log(endOfHour(0, dates).toISOString(), endOfHour("2024-02-03T04:05:06Z").toISOString(), calls);
console.log(seen[0] === stamp, seen[1] === undefined);
seen.length = 0;
console.log(endOfMinute(0, dates).toISOString(), calls, seen[0] === stamp);
seen.length = 0;
const rex = new Dog(8);
const none: Opts<Dog> = {};
console.log(endDefault(rex, none) === rex, rex.n, endDefault(rex, opts) === rex, calls, seen[1] === mk);
