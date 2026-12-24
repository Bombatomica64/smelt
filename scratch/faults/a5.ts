function g(): string { class P { m(): P { return new P(); } toString(): string { return 'p'; } } const u: unknown = new P().m(); return String(u); }
console.log(g());
