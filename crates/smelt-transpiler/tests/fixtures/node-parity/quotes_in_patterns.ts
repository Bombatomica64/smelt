// A quote inside a regular expression opens no text, and `@` after it is no
// decorator.
const quoted = /["'`](\w+)/g;
const handle = "a '\
@b 'c";
console.log(handle.replace(quoted, "<$1>"), 6 / 2, `${`x`}
@y`, "'".length / 1);
export {};
