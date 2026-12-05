// A generic function whose return type is a union containing its type
// parameter (`T | string`), called with typed and with erased (`any`,
// `unknown`, JSON) arguments, and filled from an erased value in its body.
// Each must print what Node prints; a typed caller keeps `T` typed.

/** `T | string`, the `T` arm filled from the argument. */
function pick<T>(x: T, d: string): T | string {
  if (x === null || x === undefined) return d;
  return x;
}

/** `T | string` filled from an erased value inside the body. */
function orText<T>(value: T, raw: string): T | string {
  const erased = JSON.parse(raw) as any;
  return erased === 0 ? value : erased;
}

/** A bare `T` return beside the union ones, called both ways. */
function id<T>(x: T): T {
  return x;
}

const typed: number | string = pick(5, "dflt");
const flag = pick(true, "dflt");
console.log(typed, flag, id(9));
const raw: any = JSON.parse('{"a":1}');
console.log(JSON.stringify(pick(raw, "dflt")), JSON.stringify(id(raw)));
const u: unknown = JSON.parse("3");
console.log(String(pick(u, "dflt")));
console.log(pick(JSON.parse("null"), "dflt"));

const a: number | string = orText(5, "0");
const b: number | string = orText(5, '"txt"');
const c: number | string = orText(5, "9");
console.log(a, b, c, typeof b, typeof c);
const d = orText({ k: 1 }, '"s"');
console.log(typeof d === "string" ? d : d.k);
const e = orText({ k: 1 }, "0");
console.log(typeof e === "string" ? e : e.k);
console.log(JSON.stringify(orText(raw, "0")), JSON.stringify(orText(raw, '"t"')));

/** A demoted callee (an erased value fills its `T[]` arm): `T[] | string` read back arm by arm. */
function listOr<T>(items: T[], raw: string): T[] | string {
  const erased = JSON.parse(raw) as any;
  return erased === 0 ? items : erased;
}
console.log(JSON.stringify(listOr([1, 2], "0")), listOr([1], '"plain"'), JSON.stringify(listOr([1], "[7]")));

/** `T | U` whose `U` is narrowed and read (`u.length`), with an erased caller. */
function either<T, U>(x: T, u: U): T | U {
  if (typeof u === "string" && u.length > 3) return u;
  return x;
}
const long: number | string = either(5, "long string");
const short: number | string = either(6, "s");
console.log(long, short, JSON.stringify(either(raw, "abcdef")), JSON.stringify(either(raw, 1)));
