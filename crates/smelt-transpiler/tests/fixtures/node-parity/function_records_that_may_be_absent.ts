// Records built from functions, read where they may be absent.
interface Named { name: string; length: number }
function hello(a: number, b: number): number { return a + b; }
const other = (x: number): number => x;
const list: Named[] = [hello, other, { name: "hello", length: 2 }];

const byName = new Map<string, Named>();
byName.set("hello", hello);
byName.set("other", other);
console.log(list[0] === hello, hello === list[0], list[1] === hello, list[2] === hello, list[9] === hello);
console.log(list[0] === byName.get("hello"), list[1] === byName.get("hello"), list[9] === byName.get("none"));
console.log(list[0] !== list[0], list[0] !== list[1], list[8] !== list[9], list[0] == byName.get("hello"));
console.log(byName.get("none") === hello, byName.get("other") === other);
function kinds(a: Named | null, b: Named | undefined, c: Named | null | undefined): void {
  console.log(a === c, b === c, a == b, a === a, b === b, c === c, a == c, b == c, c === hello);
}
kinds(null, undefined, null);
kinds(null, undefined, undefined);
kinds(hello, hello, hello);
kinds(hello, undefined, other);
const fns = [hello, (a: number, b: number): number => a * b];
const fromList: Named = fns[0]!;
const fromMap: Named = new Map([["k", other]]).get("k")!;
console.log(fromList === hello, fromList === fns[0], fromList === fns[1], fromList.name, fromList.length, fromMap === other, fromMap.name);
