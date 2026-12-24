class S { seen = new Set<string>(); l = "q"; } function f(s: S): void { s.seen.add(s.l); } const s = new S(); f(s); console.log(s.seen.size);
