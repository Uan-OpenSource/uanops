const fs = require('node:fs');
const { greeting } = require('@lighthouse/crew');

fs.mkdirSync('dist', { recursive: true });
fs.writeFileSync('dist/index.html', `<h1>${greeting('visitor')}</h1>\n`);
console.log('Built dist/index.html');
