// A length allocation filled in order by a counting loop is built by
// appending (`list_ascending_fill`); every other shape keeps its holes.

function chunk<T>(arr: readonly T[], size: number): T[][] {
  const chunkLength = Math.ceil(arr.length / size);
  const result: T[][] = Array(chunkLength);
  for (let index = 0; index < chunkLength; index++) {
    const start = index * size;
    result[index] = arr.slice(start, start + size);
  }
  return result;
}

function squares(n: number): number[] {
  const out: number[] = new Array(n);
  for (let i = 0; i < n; i++) {
    out[i] = i * i;
  }
  return out;
}

// The inner allocation runs once per outer iteration; each row is filled
// in order and read only after its loop.
function grid(rows: number, cols: number): string[] {
  const lines: string[] = [];
  for (let r = 0; r < rows; r++) {
    const row: number[] = Array(cols);
    for (let c = 0; c < cols; c++) {
      row[c] = r * 10 + c;
    }
    lines.push(row.length + ":" + row.join(","));
  }
  return lines;
}

// Every slot, read by index (a hole reads as `undefined`).
function show(xs: number[]): string {
  const parts: string[] = [];
  for (let i = 0; i < xs.length; i++) {
    parts.push(String(xs[i]));
  }
  return xs.length + ":" + parts.join(",");
}

// Reads the slot after the one it writes: the hole must be seen.
function peeksAhead(n: number): string[] {
  const out: number[] = Array(n);
  const seen: string[] = [];
  for (let i = 0; i < n; i++) {
    seen.push(String(out[i + 1]) + "/" + out.length);
    out[i] = i;
  }
  return seen;
}

// Skips odd slots: they stay holes and the length is still n.
function skipsOdd(n: number): string {
  const out: number[] = Array(n);
  for (let i = 0; i < n; i++) {
    if (i % 2 === 1) {
      continue;
    }
    out[i] = i;
  }
  return show(out);
}

// Leaves early: the tail stays holes.
function stopsEarly(n: number): string {
  const out: number[] = Array(n);
  for (let i = 0; i < n; i++) {
    if (i === 2) {
      break;
    }
    out[i] = i + 10;
  }
  return out.length + ":" + String(out[3]);
}

// A closure reads the list while the loop fills it.
function readByClosure(n: number): string[] {
  const out: number[] = Array(n);
  const last = (): string => String(out[n - 1]) + "/" + out.length;
  const seen: string[] = [];
  for (let i = 0; i < n; i++) {
    seen.push(last());
    out[i] = i;
  }
  return seen;
}

// A throw into a catch in the same function abandons the fill half-way.
function caughtMidway(n: number): string {
  const out: number[] = Array(n);
  try {
    for (let i = 0; i < n; i++) {
      if (i === 2) {
        throw new Error("stop");
      }
      out[i] = i;
    }
  } catch (error) {
    return "caught " + out.length + ":" + String(out[2]);
  }
  return "done";
}

// Stores that overwrite, append at the end, and leave a gap.
function stores(): string {
  const xs: number[] = [1, 2];
  xs[0] = 7;
  xs[2] = 8;
  xs[5] = 9;
  const nested: number[][] = [[1]];
  nested[1] = [2];
  nested[3] = [4];
  return show(xs) + " " + nested.length + ":" + nested[3].join(",");
}

const input: number[] = [];
for (let i = 0; i < 10; i++) {
  input.push(i);
}
console.log(JSON.stringify(chunk(input, 3)));
console.log(JSON.stringify(chunk(input, 5)));
console.log(JSON.stringify(chunk([] as number[], 4)));
console.log(JSON.stringify(chunk(["a", "b", "c"], 2)));
console.log(squares(5).join(","), squares(0).length);
console.log(peeksAhead(3).join(" "));
console.log(skipsOdd(5));
console.log(stopsEarly(5));
console.log(readByClosure(3).join(" "));
console.log(caughtMidway(4));
console.log(stores());
console.log(grid(3, 4).join(" | "), grid(2, 0).join(" | "));
