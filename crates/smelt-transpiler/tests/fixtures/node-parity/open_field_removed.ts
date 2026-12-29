// A named property of the signature's own type, taken out by a key the program computes.
class Bag {
  [key: string]: number;
  size = 1;
}
class Tags {
  [key: string]: string | undefined;
  name?: string;
}

function drop(bag: Bag, key: string): void {
  delete bag[key];
}
function pick(): string {
  return ["si", "ze"].join("");
}

const typed = new Bag();
typed["other"] = 5;
drop(typed, pick());
console.log(typed.size, typed["size"], Object.keys(typed), "size" in typed);
typed.size = 7;
console.log(typed.size + 1, typed[pick()], Object.keys(typed));

const tags = new Tags();
tags["name"] = "a";
tags["more"] = "b";
delete tags["name"];
console.log(tags.name, tags, Object.keys(tags));
export {};
