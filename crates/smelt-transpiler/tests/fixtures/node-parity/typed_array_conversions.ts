// An integer typed array stores `ToInt8` .. `ToBigUint64` of what it is given:
// the integer part modulo two to the width, and 0 for NaN and the infinities.
// `Uint8ClampedArray` saturates and rounds ties to even instead.

const values: number[] = [
  0, -0, 0.5, -0.5, 1.9, -1.9, 127, 128, -128, -129, 255, 256, -1, -256,
  32767, 32768, -32769, 65535, 65536, 2147483647, 2147483648, -2147483648,
  -2147483649, 4294967295, 4294967296, 4294967297, -4294967297,
  2 ** 53, 2 ** 53 + 2, -(2 ** 53) - 2, 2 ** 63, 2 ** 63 + 2048, -(2 ** 63),
  -(2 ** 63) - 2048, 2 ** 64, 2 ** 64 + 4096, -(2 ** 64) - 4096, 2 ** 80 + 2 ** 30,
  1e300, -1e300, Number.MAX_VALUE, 5e-324, Infinity, -Infinity, NaN,
];

function concrete(): void {
  console.log(Array.from(new Int8Array(values)).join());
  console.log(Array.from(new Uint8Array(values)).join());
  console.log(Array.from(new Uint8ClampedArray(values)).join());
  console.log(Array.from(new Int16Array(values)).join());
  console.log(Array.from(new Uint16Array(values)).join());
  console.log(Array.from(new Int32Array(values)).join());
  console.log(Array.from(new Uint32Array(values)).join());
}

// The other ways to store an element convert the same way.
function writes(): void {
  const view = new Int32Array(4);
  view[0] = Infinity;
  view[1] = 2 ** 64;
  view[2] = -(2 ** 63) - 2048;
  view.fill(2 ** 63 + 2048, 3);
  console.log(Array.from(view).join());
  const copied = new Uint8Array(3);
  copied.set(new Float64Array([Infinity, 2 ** 63 + 2048, -(2 ** 64) - 4096]));
  console.log(Array.from(copied).join());
  const data = new DataView(new ArrayBuffer(8));
  data.setInt32(0, -Infinity);
  data.setUint16(4, 2 ** 64 + 4096);
  console.log(data.getInt32(0), data.getUint16(4));
}

// A view behind `any` stores through the erased element codec.
function erased(): void {
  const ints: any = new Int32Array(values.length);
  const shorts: any = new Uint16Array(values.length);
  const bytes: any = new Int8Array(values.length);
  const clamped: any = new Uint8ClampedArray(values.length);
  for (let i = 0; i < values.length; i++) {
    ints[i] = values[i];
    shorts[i] = values[i];
    bytes[i] = values[i];
    clamped[i] = values[i];
  }
  console.log(Array.from(ints).join());
  console.log(Array.from(shorts).join());
  console.log(Array.from(bytes).join());
  console.log(Array.from(clamped).join());
}

// Random bit patterns reach every exponent: the bitwise operators and the
// 32-bit views state the same `ToInt32`/`ToUint32`.
function sampled(): void {
  const words = new Uint32Array(2);
  const double = new Float64Array(words.buffer);
  const int = new Int32Array(1);
  const uint = new Uint32Array(1);
  let state = 0x9e3779b9;
  const next = (): number => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
  let digest = 0;
  let disagreements = 0;
  for (let i = 0; i < 20000; i++) {
    words[0] = next();
    // Half the samples keep the exponent near the 2^31..2^85 range where wrapping shows.
    const high = next();
    words[1] = i % 2 === 0 ? high : ((high & 0x800fffff) | ((1023 + 20 + (i % 70)) << 20)) >>> 0;
    const value = double[0];
    int[0] = value;
    uint[0] = value;
    if (int[0] !== (value | 0) || uint[0] !== value >>> 0) {
      disagreements++;
    }
    digest = (Math.imul(digest, 31) + (value | 0)) | 0;
  }
  console.log(digest, disagreements);
}

concrete();
writes();
erased();
sampled();
