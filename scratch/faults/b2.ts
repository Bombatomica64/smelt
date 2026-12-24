function g(): void { const xs: { m(): string }[] = []; class P { m(): string { xs.push(new P()); return 'p'; } } xs.push(new P()); console.log(xs.length); } g();
