class Q { constructor(public xs: Q[]) {} toString(): string { this.xs.push(new Q([])); return 'q' + this.xs.length; } }
function g(xs: Q[]): string { return String(xs[0]) + `${xs[0]}`; }
const l: Q[] = []; l.push(new Q(l)); console.log(g(l), l.length);
