// A record that a generic closure puts among others is the one it was given.
interface Item { a: number; b?: string }
interface Bare { a: number; b: string }
const bare = (): Bare => ({ a: 1, b: "x" });
const seen = (o: Bare, there: Item | undefined): void => { if (there) there.a += 5; o.b = "y"; console.log(o.a, there?.a, there?.b); };
{ const add = <T>(l: T[], x: T): void => { l.push(x); }; const l: Item[] = []; const o = bare(); add<Item>(l, o); seen(o, l[0]); }
export {};
