// Lists of records of which only fields are read: each is stored as one array per field.
/** @columns */
interface Reading {
  station: number;
  rain: number;
  wind: number;
  note: string;
  tags: string[];
  gust: number | undefined;
}

function readings(count: number): Reading[] {
  const out: Reading[] = [];
  for (let i = 0; i < count; i++) {
    out.push({ station: i % 3, rain: i * 1.5, wind: (i * 7) % 10, note: `n${i}`, tags: [`t${i}`], gust: i % 2 ? i : undefined });
  }
  return out;
}

// Loops over one or two of the fields, in each form a loop has.
function rain(all: Reading[]): number {
  let sum = 0;
  for (const one of all) sum += one.rain;
  return sum;
}
function windy(all: Reading[], limit: number): string[] {
  const names: string[] = [];
  for (const { wind, note } of all) if (wind > limit) names.push(note);
  return names;
}
function hottest(all: Reading[]): number {
  let best = -1;
  for (let i = 0; i < all.length; i++) if (all[i].wind > best) best = all[i].wind;
  return best;
}
function backwards(all: Reading[]): string {
  let text = "";
  let i = all.length;
  while (i-- > 0) text += all[i].note;
  return text;
}

// The list grows while an element of it is read.
function grow(all: Reading[], limit: number): number {
  let steps = 0;
  for (const one of all) {
    if (all.length < limit) all.push({ station: one.station + 10, rain: one.rain, wind: one.wind, note: one.note + "'", tags: one.tags, gust: undefined });
    if (one.note.length > 20) break;
    steps++;
  }
  return steps;
}

// A list that others hold is the same list.
const shared: Reading[] = readings(2);
function record(note: string): void {
  shared.push({ station: 9, rain: 0.25, wind: 3, note, tags: [], gust: undefined });
}

class Station {
  readonly log: Reading[] = [];
  constructor(readonly name: string) {}
  add(rainfall: number): this {
    this.log.push({ station: 1, rain: rainfall, wind: 0, note: this.name, tags: [this.name], gust: 2 });
    return this;
  }
  total(): number {
    return this.log.reduce((sum, one) => sum + one.rain, 0);
  }
}

const all = readings(7);
console.log(rain(all), windy(all, 4), hottest(all), backwards(all));
console.log(all.length, all.some((one) => one.wind === 9), all.every((one) => one.rain >= 0));
console.log(all.findIndex((one) => one.note === "n4"), all.findLastIndex((one) => one.station === 0), all.findIndex((one) => one.rain < 0));
console.log(all.map((one) => one.note + one.tags.length).join(), all.map((one, i) => one.rain * i));
console.log(all.reduce((sum, one, i, list) => sum + one.wind * i + list.length, 0), all.reduceRight((text, one) => text + one.note, ""));
all.forEach((one, i) => {
  if (one.gust !== undefined) console.log(i, one.gust, one.gust ?? "none");
});
all.forEach((one) => {
  if (all.length < 9) all.push({ station: one.station, rain: 100, wind: 1, note: "late", tags: [], gust: undefined });
});
console.log(all.length, rain(all), all[7].note, all[8].station);

const alias = all;
alias.push({ station: 0, rain: 1000, wind: 0, note: "alias", tags: ["x", "y"], gust: 1 });
console.log(rain(all), all[all.length - 1].tags.length, all[all.length - 1].tags[1]);
console.log(alias[0].tags.join());

console.log(grow(all, 20), all.length, all[19].note, all[19].station);
record("first");
record("second");
console.log(shared.length, rain(shared), shared[3].note);
const station = new Station("Pisa").add(3).add(4.5);
console.log(station.total(), station.log.length, rain(station.log));

const made = [1, 2, 3].map((n): Reading => ({ station: n, rain: n / 4, wind: n, note: "m", tags: [], gust: n }));
console.log(rain(made), windy(made, 1));
const groups: Reading[][] = [readings(2), readings(3), []];
for (const group of groups) console.log(group.length, rain(group));

const last = [rain, hottest].map((measure) => measure(readings(4)));
console.log(last);
try {
  console.log(all[100].note);
} catch (error) {
  console.log(error instanceof TypeError, (error as Error).message);
}
const later = (): number => shared.length + shared[0].wind;
record("third");
console.log(later());

// List methods in a row, from such a list and over records that are made on the way.
console.log(all.map((one) => one.rain * 2).filter((rain) => rain > 1).map((rain, i) => rain + i).join());
console.log(all.map((one) => one.wind).some((wind) => wind > 2), all.map((one) => one.note).filter((note) => note !== "a").length);
console.log([1, 2, 3].map((n): Reading => ({ station: n, rain: n / 4, wind: n, note: "m" + n, tags: ["t"], gust: n })).map((one) => one.note + one.wind).join());
console.log([1, 2, 3].map((n): Reading => ({ station: n, rain: n / 4, wind: n, note: "m" + n, tags: ["t"], gust: n })).every((one, i) => one.wind === i + 1), [4, 5].map((n): Reading => ({ station: n, rain: n / 4, wind: n, note: "m" + n, tags: ["t"], gust: n })).reduce((sum, one) => sum + one.rain, 1));
let blown = "";
for (const one of [1, 2, 3].map((n): Reading => ({ station: n, rain: n / 4, wind: n, note: "m" + n, tags: ["t"], gust: n }))) blown += one.note + one.tags.length + one.wind;
[6, 7].map((n): Reading => ({ station: n, rain: n / 4, wind: n, note: "m" + n, tags: ["t"], gust: n })).forEach((one) => { blown += one.note; });
console.log(blown);
const growing = readings(3);
growing.forEach((one) => { growing.push({ station: one.wind, rain: one.wind / 4, wind: one.wind, note: "m" + one.wind, tags: ["t"], gust: one.wind }); });
console.log(growing.map((one) => { if (growing.length < 9) growing.push({ station: one.wind, rain: one.wind / 4, wind: one.wind, note: "m" + one.wind, tags: ["t"], gust: one.wind }); return one.wind; }).filter((wind) => wind >= 0).length, growing.length);
