function a({ x = 1, y }: { x?: number; y?: string } = {}): string {
  return `${x}|${y}`;
}
console.log(a(), a(undefined), a({}), a({ x: undefined }), a({ x: 3, y: "k" }), a.length);
const c = ({ n }: { n: number }, { m = n * 2 }: { m?: number } = {}): number => n + m;
console.log(c({ n: 1 }), c({ n: 1 }, {}), c({ n: 1 }, { m: 7 }), c.length);
const cs = [c];
console.log(cs[0]({ n: 2 }), cs[0]({ n: 2 }, undefined));
class K {
  v: string;
  constructor(first: string, { s = "d" + first, ...o }: { s?: string; t?: number } = {}) {
    this.v = s + JSON.stringify(o);
  }
}
console.log(new K("1").v, new K("1", { t: 2 }).v, K.length);
export {};
