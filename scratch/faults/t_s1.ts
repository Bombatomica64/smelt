class S { seen = new Set<string>(); add(x: string): void { this.seen.add(x); } } const s = new S(); s.add("a"); s.seen.add("b"); console.log(s.seen.size);
