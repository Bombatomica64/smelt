/** Comparators that take fewer than two items. */
const xs = [3, 1, 2], zero = (): number => 0, one = (a: number): number => a - 2;
console.log(xs.sort(zero), [...xs].sort(() => 0), xs.toSorted(zero), ["b", "a"].sort(zero), [5, 4].sort(one));
try { xs.sort(() => { throw new Error("c"); }); } catch (e) { console.log((e as Error).message); }
const fail = (): number => { throw new Error("d"); };
try { xs.sort(fail); } catch (e) { console.log((e as Error).message); }
const loose: any[] = [2, 1]; console.log(loose.sort(zero));
const maybe: (() => number) | undefined = xs.length > 2 ? zero : undefined; console.log(xs.sort(maybe));
const people = [{ n: 2 }, { n: 1 }]; let asked = 0; people.sort(() => { asked += 1; return 0; }); console.log(people, asked > 0);
export {};
