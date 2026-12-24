function g(): boolean { class P { m(): P { return new P(); } } const u: unknown = new P(); return u instanceof P; }
console.log(g());
