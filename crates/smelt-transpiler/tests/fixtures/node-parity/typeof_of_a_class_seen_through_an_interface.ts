// A class is a function, also where the program sees it through an interface.
export {};

interface Labeled {
  label: string;
}
class Holder {
  static label = "static";
}
class Below extends Holder {
  static extra = 1;
}
class Tag {
  label = "tag";
}

const all: Labeled[] = [Holder, new Tag(), { label: "plain" }, Below];

function kindOf(seen: Labeled): string {
  switch (typeof seen) {
    case "function":
      return "class " + seen.label;
    case "object":
      return "object " + seen.label;
    default:
      return "other";
  }
}

for (const seen of all) {
  console.log(typeof seen, typeof seen === "function", typeof seen === "object", typeof seen !== "function");
  if (typeof seen === "function") {
    console.log("class", seen.label);
  } else {
    console.log("value", seen.label);
  }
  console.log(kindOf(seen));
  const mixed: Labeled | string = seen.label === "tag" ? "text" : seen;
  console.log(typeof mixed, typeof mixed === "function", typeof mixed === "object", typeof mixed === "string");
  if (typeof mixed === "object") {
    console.log("object arm", mixed.label);
  } else if (typeof mixed !== "string") {
    console.log("class arm", mixed.label);
  }
  if (typeof mixed !== "object") {
    console.log("no object", typeof mixed === "string" ? mixed : mixed.label);
  }
}

const found = all.find((one) => one.label === "static");
const missing = all.find((one) => one.label === "no");
console.log(typeof found, typeof missing, typeof found === "function", typeof missing === "object");
const none: Labeled | null = all.length > 9 ? all[0]! : null;
console.log(typeof none, typeof none === "object", typeof none === "function");

// No class has `size` among its statics, so the interface says it.
interface Sized {
  size: number;
}
const sized: Sized[] = [{ size: 1 }];
console.log(typeof sized[0], typeof sized[0] === "object");
