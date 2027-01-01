// A list by field held by an object, in a program that prints only strings: other values
// are cloned and written as JSON.
/** @columns */
interface Reading { at: number; rain: number; wind: number; note: string }
interface Limits { name: string; values: number[] }
class Station {
  readonly log: Reading[] = [];
  constructor(readonly name: string) {}
  add(rain: number): void {
    this.log.push({ at: this.log.length, rain, wind: rain * 3, note: this.name });
  }
  rain(): number {
    let sum = 0;
    for (const one of this.log) sum += one.rain;
    return sum;
  }
  wind(): number {
    let best = 0;
    for (const one of this.log) best = Math.max(best, one.wind);
    return best;
  }
}
const station = new Station("Pisa");
for (let i = 0; i < 4; i++) station.add(i / 2);
console.log(`${station.rain()} ${station.wind()} ${station.log.length}`);
const limits: Limits = { name: "l", values: [1, 2] };
const copy = structuredClone(limits);
copy.values.push(3);
console.log(JSON.stringify(limits) + JSON.stringify(copy));
