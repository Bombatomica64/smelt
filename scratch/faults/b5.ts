interface I { m(): string } function g(): void { const xs: I[] = []; class P { m(): string { xs.push(new P()); return 'p'; } } xs.push(new P()); console.log(xs.length); } g();
