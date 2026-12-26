// The absent values of an object read at a record type: a `null` is no number and no text.
interface Mark { score: number | null; name?: string; tag: string | null | undefined; at: Date | null; list?: number[]; }
const loose: any = { score: null, name: undefined, tag: null, at: null, list: [1] };
const mark = loose as Mark;
console.log(mark.score, mark.score === null, mark.name, mark.tag, mark.at, mark.list?.length);
function read(m: Mark): string { return m.score === null ? "none" : `${m.score + 1}`; }
console.log(read(loose), read({ ...loose, score: 2 }), (loose as Mark).name ?? "unnamed");
