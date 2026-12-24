// `includes`, `indexOf` and `lastIndexOf` where elements and argument may be absent, `NaN` or a zero of either sign.
type Row = number | null | undefined;
interface Box { v: number }
class Dog { constructor(public age: number) {} }
function find(xs: Row[], x: Row): string { return [xs.includes(x), xs.indexOf(x), xs.lastIndexOf(x)].join(); }
function maybe(xs: (number | undefined)[], x: number | undefined): string { return [xs.includes(x), xs.indexOf(x), xs.lastIndexOf(x)].join(); }
function nullable(xs: (string | null)[], x: string | null): string { return [xs.includes(x), xs.indexOf(x), xs.lastIndexOf(x)].join(); }
function plain(xs: number[], x: number | undefined): string { return [x !== undefined && xs.includes(x), xs.indexOf(x ?? NaN)].join(); }
const all: Row[] = [undefined, NaN, null, 0, 1, null, undefined, 1];
console.log(find(all, undefined), find(all, null), find(all, NaN), find(all, -0), find(all, 1), find(all, 2));
console.log(all.includes(undefined), all.includes(null), all.includes(NaN), all.includes(-0), all.includes(5));
console.log(all.indexOf(undefined), all.indexOf(null), all.indexOf(NaN), all.indexOf(-0), all.lastIndexOf(null), all.lastIndexOf(undefined));
console.log(find([null], undefined), find([undefined], null), find([], undefined), find([-0], 0));
console.log(all.indexOf(null, 3), all.indexOf(1, 5), all.lastIndexOf(1, 6), all.indexOf(undefined, -2));
console.log(maybe([NaN, -0, undefined], NaN), maybe([NaN, -0, undefined], 0), maybe([1], undefined), nullable(["a", null], null), nullable(["a", "a"], "a"), nullable(["a"], null));
console.log(plain([NaN, 1], NaN), plain([NaN, 1], 1), plain([1], undefined));
const box: Box = { v: 1 }, dog = new Dog(1);
const boxes: (Box | null)[] = [null, box, { v: 1 }, box], dogs: (Dog | undefined)[] = [new Dog(1), dog];
console.log(boxes.includes(box), boxes.includes({ v: 1 }), boxes.includes(null), boxes.indexOf(box), boxes.lastIndexOf(box), boxes.indexOf({ v: 1 }));
console.log(dogs.includes(dog), dogs.includes(new Dog(1)), dogs.includes(undefined), dogs.indexOf(dog), dogs.lastIndexOf(dog));
export {};
