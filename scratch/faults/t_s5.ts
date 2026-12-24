class R { constructor(public s: S) {} add(x: string): void { this.s.seen.add(x); } } class S { seen = new Set<string>(); } const s = new S(); new R(s).add("a"); console.log(s.seen.size);
