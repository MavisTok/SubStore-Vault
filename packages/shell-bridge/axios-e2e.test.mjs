// Drives the real upstream axios client through the native transport against a
// running Sub-Store backend (see scripts/e2e-backend.ps1). The fake IPC layer
// forwards exactly like the Rust gateway does: virtual origin -> real base.
import test from 'node:test';
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { VIRTUAL, installTransport } from './transport.mjs';

const base = process.env.SUBSTORE_E2E_A;
const require = createRequire(
  new URL('../../upstream/Sub-Store-Front-End/package.json', import.meta.url),
);

test('upstream axios works end-to-end through the native transport', { skip: !base }, async () => {
  const axios = require('axios');
  const calls = [];
  globalThis.location = { href: 'http://tauri.localhost/' };
  globalThis.window = {
    fetch: globalThis.fetch,
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        calls.push(command);
        if (command === 'list_backends') return [{ id: 'a', isActive: true }];
        if (command !== 'proxy_request') throw new Error(command);
        const { method, relativePathAndQuery, headers, body } = args.payload;
        const res = await fetch(base + relativePathAndQuery, { method, headers, body });
        return {
          status: res.status,
          headers: { 'content-type': res.headers.get('content-type') || '' },
          body: await res.text(),
        };
      },
    },
  };
  installTransport(axios);
  const api = axios.create({
    baseURL: VIRTUAL,
    headers: { 'Content-Type': 'application/json' },
  });

  const env = await api({ url: '/api/utils/env', method: 'get' });
  assert.equal(env.data.status, 'success');

  const sub = { name: 'axios-e2e', source: 'local', content: 'ss://YWVzLTI1Ni1nY206cA@192.0.2.5:1#x', process: [] };
  const created = await api({ url: '/api/subs', method: 'post', data: sub });
  assert.equal(created.data.status, 'success');

  const patched = await api({
    url: `/api/sub/${encodeURIComponent('axios-e2e')}`,
    method: 'patch',
    data: { ...sub, displayName: '中文名' },
  });
  assert.equal(patched.data.data.displayName, '中文名');

  const listed = await api({ url: '/api/subs', method: 'get', params: { t: 1 } });
  assert.ok(listed.data.data.some((s) => s.name === 'axios-e2e'));

  const blob = await api({ url: '/api/storage', method: 'get', responseType: 'blob' });
  assert.ok(JSON.parse(await blob.data.text()).subs.some((s) => s.name === 'axios-e2e'));

  // backend errors surface as axios errors carrying status code and parsed JSON body
  await assert.rejects(
    api({ url: '/api/subs', method: 'post', data: sub }),
    (e) =>
      e.response?.status >= 400 &&
      e.response?.data?.status === 'failed' &&
      typeof e.response?.data?.error === 'object',
  );
  await assert.rejects(
    api({ url: '/api/unknown-endpoint', method: 'get' }),
    (e) => e.response?.status === 404 && e.code === 'ERR_BAD_REQUEST',
  );

  const removed = await api({ url: '/api/sub/axios-e2e', method: 'delete' });
  assert.equal(removed.data.status, 'success');

  // non-virtual URLs must still use the stock adapter
  const direct = await axios.get(base + '/api/utils/env');
  assert.equal(direct.data.status, 'success');
  assert.ok(calls.includes('proxy_request'));
});
