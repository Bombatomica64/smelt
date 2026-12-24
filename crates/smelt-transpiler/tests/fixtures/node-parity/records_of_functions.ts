// A record that holds a function, given to a generic function.
let log: string[] = [];
function note<T>(name: string, value: T): T { log.push(name); return value; }
const go = note("a", { back: () => 7 });
console.log(go.back());
const deep = note("b", { inner: { back: (n: number) => n + 1, tag: "t" } });
console.log(deep.inner.back(1), deep.inner.tag);
const thing: any = { go: () => note("go", { back: () => note("back", 7) }) };
console.log(thing?.go()?.back(), log.join(" "));
