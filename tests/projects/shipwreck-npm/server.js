const express = require('express');
const { greeting, crew } = require('./lib');

const app = express();
const port = Number(process.env.PORT || 4107);
const page = (title, text) => `<!doctype html><html lang="en"><title>${title}</title><h1>${title}</h1><p>${text}</p><p><a href="/">Home</a> <a href="/about">About</a></p></html>`;

app.use((req, res, next) => { console.log(req.method, req.url); next(); });
app.get('/', (req, res) => res.send(page('Shipwreck', greeting('visitor'))));
app.get('/about', (req, res) => res.send(page('About', crew().join(', '))));

// Only this computer: the packages are old on purpose.
app.listen(port, '127.0.0.1', () => console.log(`Shipwreck is ready on http://localhost:${port}`));

setTimeout(() => { throw new Error('The hull is leaking (this crash is on purpose)'); }, 20000);
