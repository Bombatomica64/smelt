// Numbers, JSON and text with runs of plain characters around awkward ones.
const numbers = [0, -0, 1, -1, 42, 1e15, -1e15, 2 ** 53 - 1, 2 ** 53, 2 ** 53 + 2, -(2 ** 53) + 1, -(2 ** 53), 2 ** 63, -(2 ** 63), 2 ** 64, 1e20, 1e21, -1e21, 123456789012345680000, 1e-7, 0.000001, 0.1, -1.5, 5e-324, 1.7976931348623157e308, NaN, Infinity, -Infinity, 4294967296, 0.5];
for (const value of numbers) console.log(String(value), `${value}`, '' + value, JSON.stringify(value), JSON.stringify([value]), value.toString(), value);
console.log(numbers.join(' '));
const plain = 'The quick brown fox jumps over the lazy dog. ';
const awkward = ['', '"', '\\', '\b\f\n\r\t', '\0', '\x1f', '\x7f', '\x80', 'é', '\u2028', '\u2029', '\ud83d', '\ude00', '😀', '\ude00\ud83d', '\ufeff', '\uffff', '日本語'];
const lengths = [0, 1, 62, 63, 64, 65, 127, 128, 129, 200];
for (const piece of awkward) {
  for (const length of lengths) {
    const start = plain.repeat(5).slice(0, length);
    const text = start + piece + 'end' + piece + piece;
    const json = JSON.stringify(text);
    const back = JSON.parse(json) as string;
    console.log(length, text.length, json.length, back === text, back.length, json);
    console.log(JSON.stringify({ [text]: [text] }) === `{${json}:[${json}]}`, encodeURIComponent(text.toWellFormed()).length, new TextEncoder().encode(text).length);
  }
}
const mixed = awkward.join(plain);
console.log(mixed.toWellFormed());
console.log(JSON.stringify(mixed), new TextDecoder().decode(new TextEncoder().encode(mixed)).length);
console.log(JSON.stringify({ a: -0, b: 1e21, c: [NaN, 1.0], 'kéy\n': 'ca"fé' }, null, 2));
