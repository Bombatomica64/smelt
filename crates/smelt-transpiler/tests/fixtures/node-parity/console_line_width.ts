// `console.log` keeps a value on one line up to a total width and breaks it one
// character later: each value below grows through that limit.
class Point {
  label: string;
  constructor(label: string) { this.label = label; }
}

for (let width = 58; width <= 72; width += 1) {
  const text = "x".repeat(width);
  console.log({ text });
  console.log([text]);
  console.log([text.slice(2), 1]);
  console.log({ text: text.slice(20), other: 1.5, last: true });
}
for (let width = 48; width <= 66; width += 1) {
  const text = "y".repeat(width);
  console.log(new Point(text));
  console.log({ outer: { text } });
  console.log({ outer: { inner: [text] } });
  console.log(new Set([text]));
  console.log(new Map([["key", text]]));
}
// Text that prints wider or narrower than it is long.
for (let width = 24; width <= 36; width += 1) {
  console.log({ wide: "字".repeat(width) });
}
for (let width = 54; width <= 68; width += 1) {
  console.log({ marks: "e\u0301".repeat(4) + "z".repeat(width) });
}
export {};
