import type { int32 } from "bun";
class C { n: int32 = 2147483647; bump(): void { if (this.n < 2147483647) { this.reset(); this.n = this.n + 1; } } reset(): void { this.n = 2147483647; } } const c = new C(); c.n = 0; c.bump(); console.log(c.n);
