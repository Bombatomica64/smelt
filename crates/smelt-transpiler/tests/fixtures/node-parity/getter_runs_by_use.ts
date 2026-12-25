// A getter runs once for each time the source reads the property, whatever the
// expression around it needs: a truth test, a fallback, a comparison, a call.
let runs = 0;
let log: string[] = [];

class Meter {
  #left: number;
  constructor(start: number) { this.#left = start; }
  get value(): number { runs++; return this.#left--; }
  get ratio(): number { runs++; return NaN; }
  get label(): string { runs++; return this.#left > 0 ? "on" : ""; }
  get maybe(): number | undefined { runs++; return this.#left > 0 ? this.#left : undefined; }
  get items(): number[] { runs++; return [this.#left, 7]; }
  get own(): Meter { runs++; return this; }
  get flag(): boolean { runs++; return true; }
}
class Quiet extends Meter {
  get value(): number { runs++; log.push("quiet"); return 0; }
}

const show = (label: string, value: unknown): void => {
  console.log(label, value, runs);
  runs = 0;
};

const meter = new Meter(5);
if (meter.value) show("if", true);
if (!meter.value) show("not", true); else show("not", false);
show("ternary", meter.value ? "yes" : "no");
show("or", meter.value || 100);
show("or", meter.value || 100);
show("or zero", meter.value || 100);
show("and", meter.value && "taken");
show("nan", meter.ratio || "nan");
show("typeof", typeof meter.value);
show("coalesce", new Meter(1).maybe ?? "none");
show("coalesce", new Meter(0).maybe ?? "none");
show("text", new Meter(0).label || "empty");
show("text", new Meter(3).label || "empty");
show("chain", new Meter(4).own.own.value);
show("list", meter.items[1]! + meter.items.length);
show("flag", meter.flag && !meter.flag);

let turns = 0;
const counter = new Meter(3);
while (counter.value) turns++;
show("while", turns);

const quiet: Meter = new Quiet(9);
show("override", quiet.value || "zero");
show("log", log.join());

// Order: the getter runs before what stands to its right.
const order: string[] = [];
class Left { get part(): number { order.push("left"); return 1; } }
const right = (): number => { order.push("right"); return 2; };
const left = new Left();
show("sum", left.part + right());
show("pair", [left.part, right(), left.part].join());
show("order", order.join());
const test = (m: Meter): string => { try { return m.value > 0 ? "more" : "done"; } finally { runs += 10; } };
show("try", test(new Meter(1)));
