// Functions as keys in a program with nothing dynamic in it.
const inc = (a: number): number => a + 1;
const twice = (a: number): number => a * 2;
const names = new Map<(a: number) => number, string>([[inc, "inc"]]);
names.set(twice, "twice");
console.log(names.size, names.has(inc), names.get(twice) ?? "none", names.delete(inc), names.size);
