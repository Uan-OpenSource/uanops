const express = require('express');
const { greeting, crew } = require('@lighthouse/crew');

const app = express();
const port = Number(process.env.PORT || 4102);
const page = (title, text) => `<!doctype html><html lang="en"><title>${title}</title><h1>${title}</h1><p>${text}</p><p><a href="/">Home</a> <a href="/about">About</a></p></html>`;

app.use((req, res, next) => { console.log(req.method, req.url); next(); });
app.get('/', (req, res) => res.send(page('Lighthouse', greeting('visitor'))));
app.get('/about', (req, res) => res.send(page('About', crew().join(', '))));

// Only this computer: the packages are old on purpose.
app.listen(port, '127.0.0.1', () => console.log(`Lighthouse is ready on http://localhost:${port}`));
