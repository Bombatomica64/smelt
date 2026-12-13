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
