// The items of a list written `as const` are the texts it was written with.
const VERBS = ["get", "post"] as const;
const SIZES = ["small", "large", "small"] as const;
const MIXED = ["get", 1] as const;
class Api {
  get = (path: string): string => "none " + path;
  post = (path: string): string => "none " + path;
  constructor() { VERBS.forEach((verb) => { this[verb] = (path: string) => verb + " " + path; }); }
}
const stock = { small: 1, large: 2 };
const api = new Api();
for (const verb of VERBS) console.log(api[verb]("/a"));
for (const size of [...SIZES]) stock[size] += 1;
console.log(stock.small, stock.large, VERBS.length, VERBS.join(), SIZES[1]);
for (const own of MIXED) console.log(typeof own === "string" ? api[own]("/b") : own + 1);
console.log(VERBS.map((verb) => api[verb](verb)).join(";"), VERBS.indexOf("post"));
// A list with a declared type that functions read.
type Level = "low" | "high";
const LEVELS: readonly Level[] = ["low", "high"];
class Gauge {
  low = 0;
  high = 0;
  constructor(by: number) { for (const level of LEVELS) this[level] += by; }
}
const gauge = new Gauge(3);
console.log(gauge.low, gauge.high, LEVELS.join("/"));
// A list that is searched for another text holds texts.
const UNITS = ["day", "week"] as const;
const asked: string = ["put", "day"][stock.small - 2];
for (const unit of UNITS) console.log(unit, (UNITS as readonly string[]).includes(asked));
// A list that a cast lets another text into holds texts, also where the cast is to `any`.
const GROWN = ["red", "blue"] as const;
(GROWN as unknown as string[]).push("pink");
for (const color of GROWN) console.log(color);
console.log(GROWN.length, GROWN[1], (GROWN as readonly string[])[2], GROWN.join());
const OPENED = ["up", "down"] as const;
function extend(list: any): void { list.push("left"); }
extend(OPENED);
for (const way of OPENED) console.log(way);
console.log(OPENED.length, OPENED[0], OPENED.join());
// A list made of another one, and an empty one.
const SIDES = ["north", "south"] as const;
const MORE = [...SIDES, "east"] as const;
const NONE = [] as const;
const steps = { north: 1, south: 2, east: 3 };
function all(): number { let sum = 0; for (const side of MORE) sum += steps[side]; return sum; }
for (const side of SIDES) console.log(side, steps[side]);
for (const side of MORE) console.log(side, steps[side]);
for (const none of NONE) console.log(none);
console.log(all(), MORE.length, NONE.length, JSON.stringify(NONE));
