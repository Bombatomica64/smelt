interface Seat {
  label: string;
  taken: boolean;
  price: number;
}

function reserve(log: string[], label: string): string {
  log.push(label);
  return label;
}

function fill(seats: Map<number, Seat>, log: string[]): void {
  seats.set(log.push("key"), { label: reserve(log, "left"), taken: false, price: 90 })
    .set(2, { label: reserve(log, "right"), taken: true, price: 120 });
}

const seats = new Map<number, Seat>();
const log: string[] = [];
fill(seats, log);
const first = seats.get(1);
if (first !== undefined) first.taken = true;
console.log(log.join(","), JSON.stringify(Array.from(seats.values())));
