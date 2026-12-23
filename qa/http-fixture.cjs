const http = require('node:http');
const fs = require('node:fs');

const payload = Buffer.alloc(256 * 1024);
for (let i = 0; i < payload.length; i++) payload[i] = i % 251;
const server = http.createServer((req, res) => {
  if (req.url !== '/fixture.bin') {
    res.writeHead(404).end();
    return;
  }
  let start = 0;
  let end = payload.length - 1;
  const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range || '');
  if (range) {
    start = Number(range[1]);
    if (range[2]) end = Math.min(Number(range[2]), end);
    if (start > end) {
      res.writeHead(416, { 'Content-Range': `bytes */${payload.length}` }).end();
      return;
    }
  }
  const headers = { 'Content-Length': end - start + 1, 'Accept-Ranges': 'bytes', 'Content-Type': 'application/octet-stream' };
  if (range) headers['Content-Range'] = `bytes ${start}-${end}/${payload.length}`;
  res.writeHead(range ? 206 : 200, headers);
  res.end(req.method === 'HEAD' ? undefined : payload.subarray(start, end + 1));
});
server.listen(0, '127.0.0.1', () => {
  fs.writeFileSync(process.argv[2], JSON.stringify({ port: server.address().port, bytes: payload.length }));
});
