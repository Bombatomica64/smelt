let made = 0;
function make() { made++; return { xs: [made], tag: 'm' }; }
const { xs } = make();
const [head, ...rest] = [make(), make(), make()];
const pair = { one: () => xs, two: () => head, three: () => rest };
function f() { return pair.one(); }
f().push(10); xs.push(11); pair.two().xs.push(12); head.xs.push(13); pair.three()[0].xs.push(14);
console.log(xs.join(), head.xs.join(), rest[0].xs.join(), rest.length, made, pair.one() === xs, f() === xs);
