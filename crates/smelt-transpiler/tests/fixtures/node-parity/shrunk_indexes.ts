// Indexes made by `%`, `&`, `>>`, `>>>` and a rounded `/`, on operands of both
// signs and on both sides of int32. An index that is no element reads
// `undefined`, and `-0` is the index 0.
function byConstant(): string {
  const ring = [0, 0, 0, 0];
  for (let i = 0; i < 11; i++) ring[i % 4] = i;
  return ring.join(",");
}

function negativeRemainder(): string {
  const ring = [10, 11, 12, 13];
  let out = "";
  for (let i = -5; i < 6; i++) out += `${ring[i % 4]},`;
  return out;
}

function oneTooMany(): string {
  const ring = [10, 11, 12, 13];
  let out = "";
  for (let i = 0; i < 6; i++) out += `${ring[i % 5]},`;
  return out;
}

function byLength(xs: number[]): string {
  let out = "";
  for (let i = 0; i < 5; i++) out += `${xs[i % xs.length]},`;
  return out;
}

function belowDividend(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) out += `${xs[i % 3]},`;
  return out;
}

function masked(): string {
  const slots = [0, 0, 0, 0];
  for (let i = -6; i < 7; i++) slots[i & 3] = i;
  return slots.join(",");
}

function maskTooWide(): string {
  const slots = [10, 11, 12, 13];
  let out = "";
  for (let i = 0; i < 9; i++) out += `${slots[i & 7]},`;
  return out;
}

function negativeMask(): string {
  const slots = [10, 11, 12, 13];
  let out = "";
  for (let i = -5; i < 6; i++) out += `${slots[i & -2]},`;
  return out;
}

function halves(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    out += `${xs[Math.floor(i / 2)]}:${xs[Math.trunc(i / 3)]}:${xs[i >>> 1]}:${xs[i >> 1]},`;
  }
  return out;
}

function fraction(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) out += `${xs[i / 2]},`;
  return out;
}

function negativeHalves(xs: number[]): string {
  let out = "";
  for (let i = -3; i < xs.length; i++) {
    out += `${xs[Math.floor(i / 2)]}:${xs[Math.trunc(i / 2)]}:${xs[i >> 1]}:${xs[i >>> 1]},`;
  }
  return out;
}

// A shift takes its count modulo 32, and `>>` reads 2^31 as a negative number.
function counts(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) out += `${xs[i >> 32]}:${xs[i >> 33]}:${xs[i >>> -31]},`;
  return out;
}

function pastInt32(): string {
  const slots = [10, 11, 12, 13];
  let out = "";
  for (let i = 2147483646; i < 2147483651; i++) {
    out += `${i >> 30}:${slots[i >> 30]}:${slots[i >>> 30]}:${slots[i & 3]},`;
  }
  return out;
}

function inPlace(xs: number[]): string {
  let out = "";
  for (let i = 0; i < xs.length; i++) {
    let at = i;
    while (at > 0) {
      out += `${xs[at]},`;
      at = Math.floor((at - 1) / 2);
    }
    out += `${xs[at]};`;
  }
  return out;
}

console.log(byConstant());
console.log(negativeRemainder());
console.log(oneTooMany());
console.log(byLength([1, 2, 3]), byLength([]));
console.log(belowDividend([1, 2, 3, 4, 5]), belowDividend([1]));
console.log(masked());
console.log(maskTooWide());
console.log(negativeMask());
console.log(halves([1, 2, 3, 4, 5, 6, 7]));
console.log(fraction([1, 2, 3, 4]));
console.log(negativeHalves([1, 2, 3, 4]));
console.log(counts([1, 2, 3, 4]));
console.log(pastInt32());
console.log(inPlace([1, 2, 3, 4, 5, 6, 7, 8]));
