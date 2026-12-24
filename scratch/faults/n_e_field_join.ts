class Q { constructor(public h: H) {} toString(): string { this.h.n += 1; return 'q' + this.h.n; } }
class H { n = 1; q: Q; r: Q[] = []; constructor() { this.q = new Q(this); } }
const h = new H(); h.r = [h.q, h.q]; console.log(h.r.join('/'), h.n);
