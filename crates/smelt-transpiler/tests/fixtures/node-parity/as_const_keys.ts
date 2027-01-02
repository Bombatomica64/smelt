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
