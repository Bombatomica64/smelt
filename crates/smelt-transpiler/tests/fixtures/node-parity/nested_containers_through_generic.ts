// Containers inside containers, erased by a generic body.
function f<T>(x: T): any { return x; }
const xs = [[1], [2]];
f(xs)[0][0] = 9;
console.log(JSON.stringify(xs));
const m = new Map([["a", [[1]]]]);
f(m).get("a")[0].push(5);
console.log(JSON.stringify(m.get("a")));
const maybe: (number[] | undefined)[][] = [[[1], undefined]];
f(maybe)[0][0].push(2);
console.log(JSON.stringify(maybe));
const named: [string, number[]][] = [["a", [1]]];
f(named)[0][1].push(3);
console.log(JSON.stringify(named));
const wide: [string, number, Set<string>][] = [["a", 1, new Set(["x"])]];
f(wide)[0][2].add("y");
console.log(wide[0][2].size);
const dict: Record<string, number[][]>[] = [{ k: [[1]] }];
f(dict)[0].k[0].push(4);
console.log(JSON.stringify(dict));
const tags = new Set(["x"]);
f(tags).add("y");
console.log(tags.size);
const table: Record<string, number[]> = { a: [1] };
f(table).a.push(2);
console.log(JSON.stringify(table));
