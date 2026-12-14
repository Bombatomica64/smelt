type Reading =
  | { unit: "C"; value: number; site: string }
  | { unit: "on"; active: boolean }
  | { unit: "off"; reason: string };

function tally(readings: Reading[]): number {
  let total = 0;
  for (const reading of readings) {
    if (reading.unit === "C") {
      if (reading.value > 0) total += reading.value;
    } else if (reading.unit === "on" && reading.active) {
      total++;
    }
  }
  return total;
}

function readBatch(text: string): void {
  const values: Reading[] = JSON.parse(text);
  console.log(tally(values), JSON.stringify(values));
}
readBatch("[]");
readBatch('[ { "unit" : "C", "value" : 1.5e2, "site": "München" }, {"unit":"on","active":true},{"unit":"off","reason":"cold"} ]');
readBatch('[{"unit":"on","active":false},{"unit":"C","value":-4,"site":"\\uD800"}]');
readBatch('[{"unit":"on","active":false,"active":true},{"unit":"off","reason":"cold","extra":[1,2]}]');

// A subscriber can replace a slot through a captured alias. Keep the
// reading selected before the callback and see the replacement next time.
function changing(readings: Reading[], replace: () => void): number {
  let total = 0;
  for (const reading of readings) {
    if (reading.unit === "C") {
      replace();
      total += reading.value;
    }
  }
  return total;
}
const live: Reading[] = [{ unit: "C", value: 7, site: "Z" }];
const alias = live;
console.log(changing(live, () => { alias[0] = { unit: "C", value: 9, site: "B" }; }), tally(live));
