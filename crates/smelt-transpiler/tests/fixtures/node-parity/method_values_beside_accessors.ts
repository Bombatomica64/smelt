// A method called on an object with a getter the method does not read: the getter does not run.
class Greeter {
  word = "hi";
  count = 0;
  say(): string { return this.word; }
}
class Loud extends Greeter {
  mark = "!";
  say(): string { return this.word + this.mark; }
}
const g = new Greeter();
const like: any = { word: "hi", get count() { console.log("count is read"); return 0; } };
const loud: any = { word: "hi", count: 0, get mark() { throw new Error("mark is read"); } };
console.log(g.say.call(like), g.say.apply(like), like.count);
console.log(g.say.call(loud));
const table = { say: g.say, word: "hi", get count(): number { console.log("the table is counted"); return 2; } };
console.log(table.say(), table.count);
// An instance is one, though a class of its own answers through a getter.
class Shown { constructor(public word: string, public count: number) {} say = g.say; get size(): number { return this.word.length; } }
const other = new Greeter();
other.word = "other";
const held: any = other;
console.log(g.say.call(held), g.say.call(new Loud()), new Shown("shown", 1).say(), g.say.call(new Loud() as any));
export {};
