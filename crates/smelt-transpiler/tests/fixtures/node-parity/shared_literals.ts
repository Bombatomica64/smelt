// A literal evaluated many times: what one evaluation's holder does with the text
// must never show in another's.
class Label {
  text = "label";
  suffix = "";

  grow(by: string): string {
    this.text += by;
    this.suffix += "!";
    return this.text + this.suffix;
  }
}

function start(): string {
  return "start";
}

function repeated(count: number): string {
  let text = "";
  for (let index = 0; index < count; index += 1) {
    text += "ab";
  }
  return text;
}

function grown(count: number): string[] {
  const rows: string[] = [];
  for (let index = 0; index < count; index += 1) {
    let row = "row";
    row += index;
    row += ":";
    rows.push(row);
  }
  return rows;
}

function firstOr<T>(values: T[], fallback: T): T {
  return values.length > 0 ? values[0] : fallback;
}

function described(value: unknown): string {
  return typeof value === "string" ? "text " + value : "other";
}

function kind(text: string): string {
  switch (text) {
    case "start":
      return "first";
    case "\ud83d":
      return "half";
    case "":
      return "empty";
    default:
      return "none";
  }
}

for (let turn = 0; turn < 2; turn += 1) {
  let text = start();
  text += " " + turn;
  console.log(text, start());
  console.log(repeated(3), repeated(2));
  console.log(grown(3).join(","));

  const label = new Label();
  console.log(label.grow("-a"), label.grow("-b"), new Label().text, new Label().suffix.length);

  let half = "\ud83d";
  half += "\ude00";
  console.log(half, half.length, "\ud83d".length, kind("\ud83d"), kind(half));
  console.log(kind(start()), kind(""), kind("start" + ""));

  const counts = new Map<string, number>();
  for (const word of ["a", "b", "a"]) {
    counts.set("key " + word, (counts.get("key " + word) ?? 0) + 1);
  }
  counts.set("fixed", turn);
  console.log(counts.get("key a"), counts.get("fixed"), counts.has("missing"));

  const names: { [name: string]: string } = { first: "one" };
  names["second"] = "two";
  names["first"] += "+";
  console.log(JSON.stringify(names), "second" in names);

  console.log(firstOr<string>([], "fallback"), firstOr(["given"], "fallback"));
  const erased: unknown = "erased";
  console.log(described(erased), described("direct"), described(1), erased === "erased");

  try {
    throw new Error("failed");
  } catch (error) {
    console.log((error as Error).message + "?", (error as Error).message);
  }
  console.log("abc".slice(1), "abc".toUpperCase(), "a,b".split(","), `${"in"}side`);
}

// A `case` whose text is half a surrogate pair, beside the character that such a
// half is printed as.
function half(text: string | undefined): string {
  switch (text) {
    case "\ud83d":
      return "high";
    case "\ufffd":
      return "replacement";
    case "ab":
      return "plain";
    default:
      return "other";
  }
}
console.log(half("\ud83d"), half("\ufffd"), half("\ude00"), half("ab"), half(undefined));
console.log(["\ude00", "\ufffd", "\ud83d"].map((text) => kind(text)).join(" "));
