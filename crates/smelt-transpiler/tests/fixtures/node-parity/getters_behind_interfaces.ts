interface Shorter { readonly less: number }
class Popping { items = [1, 2, 3]; get less(): number { return this.items.length; } }
const take = (shorter: Shorter): number => shorter.less;
const popping = new Popping();
console.log(take(popping)); popping.items.pop(); console.log(take(popping));
interface S { less: number }
class P { get less(): number { return 1; } }
const run = (text: () => string): void => console.log(text());
const only = (s: S): string => `${s.less}`;
run(() => only(new P()));
class Holder { visit: (s: S) => number = (s) => s.less + 1; many: ((s: S) => number)[] = [(s) => s.less + 2]; }
const holder = new Holder();
console.log(holder.visit(new P()), holder.many[0]!(new P()));
const rest = (...all: S[]): number => all.length + all[0]!.less;
console.log(rest(new P(), new P()));
function bound<T extends Shorter>(value: T): number { return value.less + value.less; }
console.log(bound(new Popping()), bound({ less: 4 }));
abstract class Open { abstract get n(): number; twice(): number { return this.n * 2; } }
class Closed extends Open { runs = 0; get n(): number { this.runs += 1; return 20 + this.runs; } }
const open: Open = new Closed();
console.log(open.n, open.twice(), new Closed().n);
export {};
