function run(n: number): string {
  class Base {
    static size = n;
    static made = 0;
    v: number;
    constructor(v: number) { this.v = v; Base.made++; }
    static grow(): number { this.size += 1; return this.size; }
    static baseSize(): number { return Base.size; }
    static create(v: number): Base { return new this(v); }
    describe(): string { return `B${this.v}/${Base.size}`; }
  }
  class Sub extends Base {
    static tag = "t" + n;
    describe(): string { return `S${this.v}/${Sub.size}/${Sub.tag}`; }
  }
  class Deep extends Sub {
    static extra = n * 3;
    w: number;
    constructor(v: number, w: number) { super(v); this.w = w; }
    static deepGrow(): number { Deep.extra += Deep.size; return Deep.extra; }
  }
  const out: string[] = [];
  out.push(`${Sub.size} ${Deep.size} ${Sub.grow()} ${Base.size} ${Sub.size} ${Sub.baseSize()} ${Deep.size}`);
  Base.size = 100;
  out.push(`${Sub.size} ${Deep.size} ${Deep.grow()} ${Sub.size} ${Deep.deepGrow()}`);
  const d = new Deep(4, 5);
  const c = Sub.create(9);
  out.push(`${d.describe()} ${d.w} ${c.describe()} ${Base.made} ${d instanceof Base} ${d instanceof Sub}`);
  out.push(`${Object.keys(Sub).join(",")}|${Object.keys(Deep).join(",")}`);
  return out.join("\n");
}
console.log(run(1));
console.log(run(10));
function makeLog(n: number) {
  class Base {
    static history: number[] = [n];
    static counts: Map<string, number> = new Map();
    static log(v: number): number { this.history.push(v); this.counts.set("k", v); return this.history.length; }
  }
  class Sub extends Base {
    static note(): string { return Sub.history.join("+") + "/" + Base.history.join("+") + "/" + Sub.counts.get("k"); }
  }
  const logged = [Base.log(1), Sub.log(2), Sub.note(), Base.history.length].join(" ");
  Base.history = [99];
  return `${logged} ${Sub.history.join("+")} ${Object.keys(Sub).join(",")}`;
}
console.log(makeLog(7));
console.log(makeLog(8));
