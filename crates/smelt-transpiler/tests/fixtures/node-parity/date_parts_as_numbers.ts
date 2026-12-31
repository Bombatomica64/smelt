// `new Date(y, m, ..)` and `Date.UTC`: parts past their range, fractions, two-digit
// years, `NaN`, a wall-clock time a zone skips and one it repeats, and dates read
// through `any`.
const parts: number[][] = [[2024, 0], [2024, 12, 31], [99, 1, 29, 5, 6, 7, 8], [100, -1], [2014, 6, 2, 12, 20, 60], [2020.9, 1.9, 1.9], [NaN, 1], [2020, Infinity], [275760, 8, 14], [-271821, 3, 19]];
for (const part of parts) {
  const at = (index: number, missing: number): number => (index < part.length ? part[index] : missing);
  const y = part[0], m = part[1], d = at(2, 1), h = at(3, 0), min = at(4, 0), s = at(5, 0), ms = at(6, 0);
  const utc = Date.UTC(y, m, d, h, min, s, ms);
  const local = new Date(y, m, d, h, min, s, ms);
  console.log(utc, local.getTime(), local.getHours(), Object.is(utc, NaN));
}
const spring = new Date(2024, 2, 31, 2, 30);
const fall = new Date(2024, 9, 27, 2, 30);
console.log(spring.getTime(), fall.getTime(), spring.getHours(), new Date(Date.UTC(2024, 1)).toISOString());
const any: any = new Date(2024, 1, 29);
console.log(any.getTime(), any instanceof Date, any.getMonth());
const set = new Date(2024, 0, 31); set.setMonth(1); set.setHours(25, 61); console.log(set.getTime(), set.setFullYear(NaN));
