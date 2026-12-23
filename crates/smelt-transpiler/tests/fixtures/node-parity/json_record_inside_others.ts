// A record that a typed `JSON.parse` builds, held by records nothing parses.
interface Part {
  name: string;
}

interface Optional {
  part?: Part;
}

interface Strict {
  part: Part;
  count: number;
}

interface Several {
  parts: Part[];
  pair: [string, Part];
}

interface Deep {
  strict: Strict;
}

class Shelf {
  constructor(
    public label: string,
    public part: Part,
  ) {}
}

function strict(part: Part): Strict {
  return { part, count: 1 };
}

const parsed: Part = JSON.parse('{"name":"bolt","size":4}');
const optional: Optional = { part: JSON.parse('{"name":"nut","size":2}') };
const several: Several = { parts: [parsed, { name: "own" }], pair: ["first", parsed] };
const deep: Deep = { strict: strict(parsed) };

console.log(JSON.stringify(parsed));
console.log(JSON.stringify(optional));
console.log(JSON.stringify(strict(parsed)));
console.log(JSON.stringify(strict({ name: "plain" })));
console.log(JSON.stringify(several));
console.log(JSON.stringify(deep));
console.log(JSON.stringify(new Shelf("top", parsed)));
console.log(optional.part?.name, deep.strict.part.name, several.parts.length);

// A getter in a record held by another.
interface Level {
  readonly value: number;
}

interface Gauge {
  level: Level;
  unit: string;
}

let reads = 0;
const level: Level = {
  get value() {
    reads += 1;
    return reads * 10;
  },
};
const gauge: Gauge = { level, unit: "bar" };
console.log(JSON.stringify(gauge));
const value = gauge.level.value;
console.log(value, reads);
