class Q { constructor(public h: H) {} toString(): string { this.h.xs.push(new Q(this.h)); return 'q' + this.h.xs.length; } }
interface H { xs: Q[]; q?: Q; n: number }
function g(h: H): string { return String(h.xs[0]) + `${h.xs[0]}`; }
const h: H = { xs: [], n: 1 }; h.xs.push(new Q(h)); console.log(g(h), h.xs.length);
