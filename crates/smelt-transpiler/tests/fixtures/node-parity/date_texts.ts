// The text of a date: the ECMAScript format, the older forms V8 reads, and the
// texts neither has. A date alone is UTC, a date and a time without a zone is local.
const texts = [
  "2026", "2026-05", "2026-05-20", "+002026-05-20", "-000001-01-01", "-000000-01-01", "+275760-09-13", "+275760-09-14",
  "2026-05-20T10:00", "2026-05-20T10:00:30", "2026-05-20T10:00:30.1", "2026-05-20T10:00:30.123456789Z", "2026-05T10:00Z",
  "2026-05-20T10:00:00+02:00", "2026-05-20T10:00:00-0330", "2026-05-20t10:00:00z", "2026-05-20T24:00", "2026-05-20T24:00:00.000Z",
  "2026-05-20T24:00:01", "2026-05-20T25:00", "2026-05-20T10", "2026-05-20T10:00:60Z", "2026-05-20T10:00:00+24:00", "2026-05-20T10:00 ",
  "2026-02-30", "2026-02-31T10:00:00Z", "2026-02-32", "2026-13-01", "2026-5-2", "2026-", "0050", "50", "2026:10",
  "5", "13", "32", "May 20, 2026", "20 May 2026 10:00:00 GMT", "Wed, 20 May 2026 10:00:00 GMT", "Wed May 20 2026 10:00:00 GMT+0200 (CEST)",
  "may 2026", "20-May-26", "5/20/2026", "2026/05/20", "5/20/26 1:05 pm", "5/20/2026 12:00 AM", "5/20/2026 13:00 PM", "10:00 5/20/2026",
  "20 May 2026 10:00 EST", "20 May 2026 10:00 PDT", "20 May 2026 10:00 GMT-8", "20 May 2026 10:00 +5:30", "20 May 2026 10:00 +12345",
  "20 May 2026 10:00 CEST", "around May 20 (a (long) day) 2026", "20 May 2026 (", "20 May 2026)", "2026-05-20 10:00", "2026-05-20 10:00:00.5Z",
  "", " ", "abc", "today 5", "today5", "NaN", "1e3", "-5", "20.05.2026", "1 2 3 4", "\u00a020 May 2026", "20 M\u00e4r 2026",
  // A wall-clock time that Rome skips and one that it repeats.
  "2026-03-29T02:30", "2026-10-25T02:30", "2026-10-25T02:59:59", "2026-10-25T03:00", "1850-01-01T00:00",
];
for (const text of texts) {
  const date = new Date(text);
  console.log(JSON.stringify(text), date.getTime(), Object.is(Date.parse(text), date.getTime()));
}

// `Date.parse` and `Date.UTC` answer numbers, also where the function is a value.
const day = Date.parse("2026-05-20");
console.log(typeof day, day.toString(), day + 1, ["2026", "May 1, 2026", "x"].map(Date.parse));
const parse = Date.parse;
const untyped: any = "20 May 2026";
console.log(parse("2026-05"), Date.parse(untyped), new Date(untyped).getTime(), Date.parse(`${2026}-01`));
const utc = Date.UTC(2026, 4);
console.log(typeof utc, utc.toString(), Date.UTC(2026));
const erased: unknown[] = [new Date("2026-05-20"), Date.UTC(2026, 4)];
console.log(erased.map((value) => value instanceof Date));

// The parts of a split text, all there or not.
function split(text: string): number[] {
  const [y, m, d] = text.split("-").map(Number);
  const held = new Date(2000, 0, 1);
  held.setDate(d);
  const timed = new Date(0);
  timed.setTime(d);
  return [Date.UTC(y, m - 1, d), new Date(y, m - 1, d).getTime(), held.getTime(), timed.getTime()];
}
console.log(split("2026-05-20"), split("2026-05"), split("x-1-2"));

// Texts made of the pieces above, in a fixed order.
const pieces = ["2026", "05", "20", "5", "77", "-", "-", "/", ":", ":", ".", " ", " ", "T", "Z", "+", "10", "00", "May", "pm", "GMT", "(", ")", "x", ","];
let state = 1;
const next = (limit: number): number => {
  state = (state * 48271) % 2147483647;
  return state % limit;
};
let valid = 0;
let sum = 0;
for (let round = 1; round <= 40000; round++) {
  let text = round % 2 === 0 ? "2026-05-" : "";
  for (let left = 1 + next(8); left > 0; left--) text += pieces[next(pieces.length)];
  const time = Date.parse(text);
  if (!Number.isNaN(time)) {
    valid++;
    sum = (sum * 31 + time / 1000) % 1000000007;
  }
  if (round % 4000 === 0) console.log(round, valid, sum);
}

// Dates far from now: years of more than four digits, before 0, and past 262142.
for (const time of [8.64e15, 8.3e15, 253402300800000, 253402300799999, -62167219200000, -62167219200001, -62198755200000, -8.3e15, -8.64e15]) {
  const far = new Date(time);
  const text = far.toISOString();
  const held: unknown = far;
  console.log(text, JSON.stringify([held]), Date.parse(text) === time, far.toUTCString());
  console.log(far.toDateString(), far.toLocaleString(), far.getTimezoneOffset(), far.getUTCFullYear(), far.getUTCDay());
  console.log(far.getFullYear(), far.getMonth(), far.getDate(), far.getDay(), far.getHours(), far.getMinutes(), far);
}
