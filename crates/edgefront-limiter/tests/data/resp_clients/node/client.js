// koa2-ratelimit with its Redis store, in front of a Koa app, pointed at
// edgefront unchanged; then node-redis sending CL.THROTTLE and an INCR
// and EXPIRE window in a MULTI, in RESP2 and RESP3. Exits non-zero,
// saying what differed, when edgefront answers anything differently
// from Redis.
'use strict';

const assert = require('node:assert/strict');
const http = require('node:http');
const Koa = require('koa');
const { RateLimit, Stores } = require('koa2-ratelimit');
const { createClient } = require('redis');

const PORT = Number(process.env.EDGEFRONT_PORT);

const CELL = [
  [0, 5, 4, -1, 60],
  [0, 5, 3, -1, 120],
  [0, 5, 2, -1, 180],
  [0, 5, 1, -1, 240],
  [0, 5, 0, -1, 300],
  [1, 5, 0, 60, 300],
];

async function koaWindow() {
  const app = new Koa();
  app.use(RateLimit.middleware({
    interval: { min: 1 },
    max: 5,
    keyGenerator: async (ctx) => `node|${ctx.get('x-client')}`,
    store: new Stores.Redis({ socket: { host: '127.0.0.1', port: PORT } }),
  }));
  app.use((ctx) => { ctx.body = 'ok'; });
  const server = http.createServer(app.callback());
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${server.address().port}/`;
  const send = async (client) => {
    const res = await fetch(url, { headers: { 'x-client': client } });
    await res.arrayBuffer();
    return [res.status, res.headers.get('x-ratelimit-remaining')];
  };
  const got = [];
  for (let i = 0; i < 7; i++) got.push(await send('a'));
  assert.deepEqual(got, [
    [200, '4'], [200, '3'], [200, '2'], [200, '1'], [200, '0'], [429, '0'], [429, '0'],
  ], 'koa2-ratelimit 5/min, 7 requests');
  assert.deepEqual(await send('b'), [200, '4'], 'koa2-ratelimit, another client');
  server.close();
}

async function clientCommands(RESP) {
  const r = createClient({ socket: { host: '127.0.0.1', port: PORT }, RESP });
  await r.connect();
  assert.equal(await r.ping(), 'PONG');
  const key = `cell:node:${RESP}`;
  const got = [];
  for (let i = 0; i < 6; i++) {
    got.push(await r.sendCommand(['CL.THROTTLE', key, '4', '1', '60']));
  }
  assert.deepEqual(got, CELL, `CL.THROTTLE in RESP${RESP}`);

  // A fixed window: INCR then EXPIRE NX in one MULTI.
  const win = `window:node:${RESP}`;
  const counts = [];
  for (let i = 0; i < 3; i++) {
    counts.push(await r.multi().incr(win).expire(win, 60, 'NX').exec());
  }
  assert.deepEqual(counts.map((c) => c[0]), [1, 2, 3], 'MULTI INCR');
  assert.deepEqual(counts.map((c) => Number(c[1])), [1, 0, 0], 'MULTI EXPIRE NX');
  const ttl = await r.ttl(win);
  assert.ok(ttl >= 59 && ttl <= 60, `TTL after EXPIRE 60: ${ttl}`);
  assert.deepEqual(await r.mGet([win, 'missing']), ['3', null], 'MGET');

  // Unsupported commands are refused and the connection carries on.
  await assert.rejects(r.eval('return 1'), /does not run scripts/, 'EVAL');
  assert.equal(await r.ping(), 'PONG', 'PING after EVAL');
  await r.quit();
}

(async () => {
  await koaWindow();
  await clientCommands(2);
  await clientCommands(3);
  console.log('node: koa2-ratelimit and node-redis ok');
  // koa2-ratelimit's store keeps its connection open.
  process.exit(0);
})().catch((e) => {
  console.error(`node: ${e.message}`);
  process.exit(1);
});
