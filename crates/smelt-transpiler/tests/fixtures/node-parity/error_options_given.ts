// Each of these classes declares no constructor.
class Plain extends Error {}
class Deep extends Plain {}
class Kept extends TypeError {}
class Point { constructor(readonly x: number, readonly y: number) {} }
class Far extends Point {}
class Wrapped extends Kept { constructor(why: string) { super(why, { cause: "wrapped" }); } }
function make(Made: new (message: string, options: { cause: number }) => Error): Error { return new Made("made", { cause: 7 }); }
const all: Error[] = [new Plain("a"), new Deep("b"), new Kept("c"), new Wrapped("d"), make(Plain), make(Deep)];
for (const one of all) console.log(one.message, one.name, "cause" in one, one.cause);
console.log(new Far(3, 4).y, all[0] instanceof Plain, all[1] instanceof Plain, all[3] instanceof Kept);
