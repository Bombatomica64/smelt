function g(): void { const xs: { toString(): string }[] = []; class P { toString(): string { xs.push(new P()); return 'p'; } } xs.push(new P()); console.log(xs.length); }
g();
