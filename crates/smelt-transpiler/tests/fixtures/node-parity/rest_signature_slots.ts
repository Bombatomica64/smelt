// A fixed-parameter arrow held at a rest signature is one function of that
// signature wherever it is stored: optional, a union arm, a record field, a
// Map or array element.
type AnyFn = (...args: number[]) => number;
const plain: AnyFn = (a) => a;
const pair: AnyFn = (a, b) => a * 10 + b;

const maybe: AnyFn | undefined = Date.now() > 0 ? plain : undefined;
console.log(maybe === plain, maybe !== undefined, maybe ? maybe(5) : -1);
let slot: AnyFn | undefined;
slot = plain;
console.log(slot === plain, slot(6));
const opt: { fn?: AnyFn } = { fn: plain };
console.log(opt.fn === plain, opt.fn ? opt.fn(7) : -1);

const either: AnyFn | string = Date.now() > 0 ? pair : "none";
console.log(typeof either === "string" ? either : either(1, 2), either === pair);

const table = new Map<string, AnyFn>([["a", plain], ["b", pair]]);
table.set("c", plain);
const got = table.get("a");
console.log(got === plain, table.get("c") === plain, table.get("b") === pair, got ? got(3) : -1);
const listed: AnyFn[] = [pair, plain];
console.log(listed[0] === pair, listed[1](8, 9), listed[0](4, 5));
const record: Record<string, AnyFn> = { p: plain, q: pair };
console.log(record.p === plain, record.q !== plain, record.q(2, 3));

// A missing positional argument is `undefined`, extra ones are ignored.
console.log(Number.isNaN(listed[0](1)), Number.isNaN(table.get("b")!(1)), plain(1, 2, 3), slot(9, 10));

// Near miss: an arrow already of the declared shape keeps its own value.
const whole: AnyFn = (...args) => args.length;
const wholeSlot: AnyFn | undefined = whole;
console.log(wholeSlot === whole, wholeSlot ? wholeSlot(1, 2) : -1, plain(4), pair(2, 5));

// A function's own arrow constant is a local of its own signature; a `Map`
// of the declared signature still takes it, by position.
function localTable(): string {
  const local: AnyFn = (a, b) => a - b;
  const byKey = new Map<string, AnyFn>([["k", local]]);
  const found = byKey.get("k");
  return `${found === local} ${found ? found(9, 4) : -1}`;
}
console.log(localTable());
