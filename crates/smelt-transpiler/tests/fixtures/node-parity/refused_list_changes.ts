/** The element Node names when a frozen, sealed or non-extensible array refuses a method:
 *  the first one its algorithm cannot write, add or delete. */
function t(f: () => unknown): string { try { return "ok " + JSON.stringify(f()); } catch (e) { return (e as Error).message; } }
const levels: [string, (o: number[]) => number[]][] = [["frozen", (o) => Object.freeze(o) as number[]], ["sealed", (o) => Object.seal(o)], ["fixed", (o) => Object.preventExtensions(o)]];
const ops: [string, (a: number[]) => unknown][] = [
  ["push", (a) => a.push(9)], ["push2", (a) => a.push(8, 9)], ["unshift", (a) => a.unshift(9)], ["pop", (a) => a.pop()], ["shift", (a) => a.shift()],
  ["splice(0,1)", (a) => a.splice(0, 1)], ["splice(1,0)", (a) => a.splice(1, 0)], ["splice(0,1,7)", (a) => a.splice(0, 1, 7)], ["splice(1,0,7)", (a) => a.splice(1, 0, 7)], ["splice(0,2,7)", (a) => a.splice(0, 2, 7)], ["splice(1)", (a) => a.splice(1)],
  ["sort", (a) => a.sort()], ["reverse", (a) => a.reverse()], ["fill", (a) => a.fill(5)], ["fill(5,1,1)", (a) => a.fill(5, 1, 1)], ["copyWithin", (a) => a.copyWithin(0, 1)], ["length=0", (a) => { a.length = 0; }], ["length=5", (a) => { a.length = 5; }],
];
for (const init of [[], [1], [3, 1, 2]]) for (const [level, set] of levels) for (const [name, op] of ops) {
  const a = set([...init]);
  const said = t(() => op(a));
  console.log(init.length, level, name, "|", said, "|", level === "sealed" ? a.length : JSON.stringify(a));
}
export {};
