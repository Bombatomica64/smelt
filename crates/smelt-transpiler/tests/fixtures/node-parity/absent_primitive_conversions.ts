type NN = number | null | undefined; type SN = string | null | undefined; type BN = boolean | null | undefined;
function num(x: NN): number { return Number(x); }
function snum(x: SN): number { return Number(x); }
function bnum(x: BN): number { return Number(x); }
function unum(x: string | number | null | undefined): number { return Number(x); }
console.log(num(3), num(null), num(undefined));
console.log(snum("4"), snum(""), snum(null), snum(undefined), snum("z"));
console.log(bnum(true), bnum(false), bnum(null), bnum(undefined));
console.log(unum("5"), unum(6), unum(null), unum(undefined));
const str = (x: NN): string => String(x);
const sstr = (x: SN): string => String(x);
const bstr = (x: BN): string => String(x);
console.log(str(3), str(null), str(undefined), sstr("a"), sstr(null), sstr(undefined), bstr(true), bstr(null), bstr(undefined));
const tpl = (x: NN, y: SN): string => `${x} ${y}`;
console.log(tpl(1, "b"), tpl(null, null), tpl(undefined, undefined));
const truth = (x: NN, y: SN, z: BN): string => [!!x, Boolean(y), z ? 1 : 0].join();
console.log(truth(1, "a", true), truth(0, "", false), truth(null, null, null), truth(undefined, undefined, undefined));
const cat = (y: SN): string => "<" + y + ">";
console.log(cat("q"), cat(null), cat(undefined));
const one = (x: number | null): number => Number(x); const two = (x?: number): number => Number(x);
console.log(one(null), one(2), two(), two(2));
class P { a = 1 }
const big = (x: bigint | null | undefined): number => Number(x);
console.log(big(5n), big(null), big(undefined));
const when = (d: Date | null | undefined): number => Number(d);
console.log(when(new Date(7)), when(null), when(undefined));
const obj = (p: P | null | undefined): boolean => Boolean(p);
console.log(obj(new P()), obj(null), obj(undefined), typeof num(null));
