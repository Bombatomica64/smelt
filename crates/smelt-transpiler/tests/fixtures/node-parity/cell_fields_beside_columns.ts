// A record marked for columns that is written through a shared name keeps its rows, and
// one that is not written has columns, in an object whose own numbers have a `Cell`.
/** @columns */
interface Shared { id: number; on: boolean; label: string }
/** @columns */
interface Reading { rain: number; wind: number; place: string }
class Station {
  total = 0;
  isWet = false;
  name: string;
  readings: Reading[] = [];
  constructor(name: string) { this.name = name; }
  add(rain: number, wind: number): void {
    this.readings.push({ rain, wind, place: this.name + this.readings.length });
    this.total += rain;
    this.isWet = this.total > 3;
  }
  sum(): number {
    let sum = 0;
    for (const one of this.readings) { sum += one.rain * one.wind; this.total++; }
    return sum;
  }
}

const list: Shared[] = [{ id: 1, on: false, label: "a" }, { id: 2, on: true, label: "b" }];
const held = list[0];
const other = held;
held.id = 7;
other.on = !other.on;
list[1].id++;
console.log(list.map((one) => `${one.id} ${one.on} ${one.label}`).join(), held === list[0], held.id);
list.unshift(other);
list[0].id += 1;
console.log(list.length, list[1].id, held.id, JSON.stringify(list));

const station = new Station("s");
station.add(1, 2);
station.add(3, 4);
const same = station;
same.add(station.total, station.readings[1].wind);
console.log(station.sum(), same.total, station.isWet, station.readings.length);
console.log(same.readings[2].place, station.readings[0].rain + same.readings[2].rain);
