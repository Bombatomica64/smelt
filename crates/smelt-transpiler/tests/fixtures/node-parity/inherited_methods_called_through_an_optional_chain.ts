class Holder<T> {
  n = 1;
  constructor(public held: T | undefined) {}
  add(x: number): number { if (x > 5) throw new Error("big"); return x + this.n; }
  find(): T | undefined { return this.held; }
  look(x: number): T | undefined { if (x > 5) throw new Error("far"); return this.held; }
}
class Words extends Holder<string> {}
function shown(words: Words | undefined): void {
  console.log(words?.add(2), words?.find(), words?.look(1));
}
const words = [new Words("a"), new Words(undefined)];
for (const one of words) shown(one);
shown(undefined);
const last: Words | undefined = words.pop();
try { last?.look(9); } catch (error) { console.log((error as Error).message); }
