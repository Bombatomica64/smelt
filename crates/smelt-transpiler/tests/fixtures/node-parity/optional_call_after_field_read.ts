class Box { seen = 0; tag?: string; hit(): number { this.seen += 1; return this.seen * 10; } maybe?(): number { this.seen += 1; return this.seen; } }
const box = new Box();
const lazy: Box | undefined = Math.random() < 2 ? box : undefined;
function three(a: number, b: number, c: number | undefined): string { return `${a} ${b} ${c}`; }
console.log(three(box.hit(), box.seen, lazy?.hit()), box.seen, lazy?.hit());
console.log([box.seen, lazy?.hit(), box.seen, box.maybe?.()]);
const sum = box.seen + (lazy?.hit() ?? 0); console.log(sum);
