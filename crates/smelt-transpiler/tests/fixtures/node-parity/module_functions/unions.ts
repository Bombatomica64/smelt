// A conditional arrow between two shapes of a union.
interface NA { k: "a"; n: number }
interface NB { k: "b"; n: number }
const pick = (a: NA, b: NB, first: boolean): NA | NB => (first ? a : b);
function main(): void { const p = pick({ k: "a", n: 1 }, { k: "b", n: 2 }, false); console.log(p.k, p.n); }
main();
export {};
