// An erased object read at a type parameter becomes the record the call names, and
// stays the one object. Every function has its own record types, so what one of
// them needs does not hide what another lacks.
function pick<T>(v: unknown, d: T): T {
  return v === undefined ? d : (v as T);
}

function onlyUndefined(): void {
  interface Cut { a: number; gone?: undefined }
  const d: Cut = { a: 0 };
  const o: any = { a: 1, gone: 5 };
  const c = pick(o, d);
  c.a = 2;
  console.log("only undefined", o.a, JSON.stringify(c), JSON.stringify(o));
}

function onlyNull(): void {
  interface Empty { a: number; gone: null }
  const d: Empty = { a: 0, gone: null };
  const o: any = { a: 1, gone: 5 };
  const c = pick(o, d);
  c.a = 2;
  o.a += 1;
  console.log("only null", o.a, c.a, JSON.stringify(c));
}

function untypedFunction(): void {
  interface Op { n: number; run: (x: number) => number }
  const d: Op = { n: 0, run: (x: number): number => -x };
  const o: any = { n: 1, run: (x: any) => x + 1 };
  const r = pick(o, d);
  r.n = 5;
  console.log("untyped function", r.n, o.run(2));
}

function anotherRecord(): void {
  interface Big { size: number; value: number }
  interface Plain { size: number }
  const d: Plain = { size: 0 };
  const o: any = { value: 1, size: 2 };
  const b: Big = o;
  b.size = 3;
  const p = pick(o, d);
  p.size += 0;
  console.log("another record", JSON.stringify(p));
}

onlyUndefined();
onlyNull();
untypedFunction();
anotherRecord();
