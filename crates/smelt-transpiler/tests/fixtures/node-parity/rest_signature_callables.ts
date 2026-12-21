// A fixed-parameter arrow contextually typed by a rest signature binds the
// rest elements positionally, and a function read out of a record, list or
// map compares by reference.
type AnyFn = (...args: number[]) => number;

// (a) Parameters at a rest signature: `a` is the first element, not the list.
const plain: AnyFn = (a) => a;
const other: AnyFn = (a) => a + 1;
const two: AnyFn = (a, b) => a * 10 + b;
const more: AnyFn = (a, ...rest) => a + rest.length;
const boxes: Record<string, AnyFn> = { p: plain, q: other, two, more };
console.log(plain(5), other(5), two(1, 2), more(1, 2, 3), boxes.more(1, 1, 1), boxes.two(3, 4));
const tup: (...args: [string, number]) => string = (s, n) => s.repeat(n);
const tups = [tup];
console.log(tup("ab", 2), tups[0]("c", 3));

// (b) Function identity through a possibly-missing element.
console.log(boxes.p === plain, boxes.q === plain, boxes["q"] === other);
console.log(boxes.p !== plain, boxes.q !== plain, boxes.z === undefined, boxes.p === undefined, boxes.z !== undefined);
const list: AnyFn[] = [plain, other];
console.log(list[0] === plain, list[1] === plain, list[1] !== other);
const byName = new Map<string, AnyFn>();
byName.set("p", plain);
console.log(byName.get("p") === plain, byName.get("p") === other, byName.get("x") === undefined, byName.get("p") !== plain);
console.log(byName.get("p") === boxes.p, byName.get("x") === boxes.z, byName.get("p") === boxes.q);

// Rest-parameter declarations (erased-rest functions) in a record.
function count(...args: number[]): number { return args.length; }
function countPlus(...args: number[]): number { return args.length + 1; }
const decls: Record<string, AnyFn> = { c: count, d: countPlus };
console.log(decls.c === count, decls.d === count, decls.c !== countPlus, decls.missing === undefined, decls.c(1, 2));
