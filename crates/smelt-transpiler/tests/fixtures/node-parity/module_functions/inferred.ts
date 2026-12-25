// The same without annotations.
var hoisted = (n: number) => n + 5;
let kept = (n: number) => n + 6;
let expression = function (n: number): number { return n + 7; };
function useAll(): string { return `${hoisted(1)} ${kept(1)} ${expression(1)}`; }
console.log(useAll());
let list = [1, 2, 3];
var record = { a: 1 };
let made = new Map<string, number>([["k", 4]]);
function useValues(): string { return `${list.length} ${record.a} ${made.get("k")}`; }
console.log(useValues());
let ahead = (n: number) => below(n) * 2;
function useAhead(): number { return ahead(3); }
function below(n: number) { return n + 1; }
var generic = <T>(value: T): T[] => [value];
function useGeneric(): string { return `${generic(1).length} ${generic("a")[0]}`; }
console.log(useAhead(), useGeneric());
export {};
