// error: the loop both changes and reassigns `xs`
let xs = [1];
for (const x of xs) { xs.push(1); xs = []; }
