interface H { n: number }
class Own implements H { reads = 0; get n(): number { this.reads += 1; return this.reads; } }
class Both implements H { kept = 1; get n(): number { return this.kept; } set n(next: number) { this.kept = next * 2; } }
class Locked { get n(): number { return 7; } }
class Below extends Both { extra = 1; }
class Mixed implements H { static get n(): string { return "static"; } n = 4; }
function read(h: H): number { return h.n; }
function write(h: H, next: number): string { h.n = next; return `${h.n}`; }
function bump(h: H): number { h.n += 1; h.n++; return h.n; }
console.log(new Own().n, new Both().n, new Locked().n, new Below().n, new Mixed().n, Mixed.n);
const own = new Own(); console.log(read(own), read(own), own.reads, own.n);
const both = new Both(); console.log(write(both, 5), both.kept, bump(both), both.kept);
const below = new Below(); console.log(write(below, 3), below.kept, below.extra);
console.log(write({ n: 1 }, 9), bump({ n: 1 }), write(new Mixed(), 8));
export {};
