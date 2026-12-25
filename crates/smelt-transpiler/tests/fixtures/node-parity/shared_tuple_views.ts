// A tuple used as an array is the same array.
const pair: [number, number] = [1, 2];
const xs: number[] = pair;
xs[0] = 9;
console.log(pair[0], (xs as unknown) === pair);
function first(list: number[]): void { list[0] = 40; list.sort((a, b) => b - a); }
first(pair);
console.log(pair);
const mixed: [string, number] = ["a", 1];
const either: (string | number)[] = mixed;
either[0] = "z";
console.log(mixed[0], mixed);
const ro: readonly [number, number] = pair;
pair[1] = 77;
console.log(ro[1], ro);
const anys: any[] = mixed;
anys[1] = 50;
console.log(mixed[1]);
