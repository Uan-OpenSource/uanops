const http = require('node:http');
const { greeting } = require('./lib');

const port = Number(process.env.PORT || 4109);
http.createServer((req, res) => {
  console.log(req.method, req.url);
  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.end(`<!doctype html><html lang="en"><title>Smuggler</title><h1>Smuggler</h1><p>${greeting('visitor')}</p></html>`);
}).listen(port, '127.0.0.1', () => console.log(`Smuggler is ready on http://localhost:${port}`));
