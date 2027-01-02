// A union read whole at one place and narrowed at another, in either order, and
// types that share a name in different functions.
interface Dot { kind: "dot"; at: number }
interface Line { kind: "line"; from: number; to: number }
interface Text { kind: "text"; words: string }
type Mark = Dot | Line | Text;

function wholeFirst(mark: Mark): string {
  const same = mark;
  const isLine = mark.kind === "line";
  if (isLine) {
    return `${same.kind} ${mark.to - mark.from}`;
  }
  return mark.kind;
}

function narrowedFirst(mark: Mark): string {
  const isText = mark.kind === "text";
  if (isText) {
    return mark.words;
  }
  const same = mark;
  const isDot = same.kind === "dot";
  return isDot ? `dot ${same.at}` : same.kind;
}

// `early` reads the types declared after it.
function declaredAfter(flag: boolean): string {
  function early(mark: Mark): string {
    const isOwn = mark.kind === "own";
    return isOwn ? `own ${mark.size}` : mark.kind;
  }
  interface Own { kind: "own"; size: number }
  interface Other { kind: "other"; label: string }
  type Mark = Own | Other;
  const late = (mark: Mark): string => {
    const isOther = mark.kind === "other";
    return isOther ? mark.label : mark.kind;
  };
  const made: Mark = flag ? { kind: "own", size: 3 } : { kind: "other", label: "o" };
  return `${early(made)} ${late(made)}`;
}

// The names of the module again, for other types.
function shadowed(flag: boolean): string {
  interface Dot { kind: "dot"; at: string }
  interface Line { kind: "line"; points: number[] }
  type Mark = Dot | Line;
  const marks: Mark[] = [{ kind: "dot", at: "x" }, { kind: "line", points: [1, 2] }];
  const first: Mark = marks[flag ? 0 : 1]!;
  const isDot = first.kind === "dot";
  return isDot ? first.at.toUpperCase() : `${first.points.length}`;
}

const marks: Mark[] = [
  { kind: "dot", at: 1 },
  { kind: "line", from: 2, to: 5 },
  { kind: "text", words: "hi" },
];
for (const mark of marks) {
  console.log(wholeFirst(mark), narrowedFirst(mark));
}
console.log(declaredAfter(true), declaredAfter(false));
console.log(shadowed(true), shadowed(false));
