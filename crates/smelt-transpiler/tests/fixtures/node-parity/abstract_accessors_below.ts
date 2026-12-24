// A base method and a base parameter read what the subclass computes.
export {};
abstract class Source { abstract readonly next: number; taken = 0; label(): string { return `L${this.next}`; } }
class Counter extends Source { get next(): number { this.taken += 1; return this.taken; } }
class Fixed extends Source { readonly next = 9; }
function viaBase(source: Source): string { return `${source.next} ${source.next} ${source.taken}`; }
console.log(viaBase(new Counter()), viaBase(new Fixed()), new Counter().label(), new Fixed().label());
class Plain { get size(): number { return 1; } }
class Bigger extends Plain { override get size(): number { return 2; } }
function sizeOf(p: Plain): number { return p.size; }
console.log(sizeOf(new Plain()), sizeOf(new Bigger()));
