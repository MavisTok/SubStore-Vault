import test from 'node:test';
import assert from 'node:assert/strict';
import {
  VIRTUAL,
  relativeTarget,
  installTransport,
  copyVirtual,
} from './transport.mjs';
test('only the virtual origin is eligible for native forwarding', () => {
  assert.equal(relativeTarget(VIRTUAL + '/api/subs?raw=1'), '/api/subs?raw=1');
  for (const value of [
    'https://other.example/api/subs',
    VIRTUAL + '.evil/api/subs',
    '//user@vault.substore.internal/api/x',
    VIRTUAL + '/a#b',
  ])
    assert.equal(relativeTarget(value), null);
});
test('bind requests to a profile, preserve body, and keep resolved clipboard links native', async () => {
  const calls = [];
  globalThis.window = {
    fetch: () => {
      throw Error('unexpected web request');
    },
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        calls.push([command, args]);
        if (command === 'list_backends') return [{ id: 'one', isActive: true }];
        if (command === 'proxy_request')
          return { status: 204, headers: {}, body: '' };
      },
    },
  };
  installTransport({ defaults: {} });
  await window.fetch(VIRTUAL + '/api/settings', {
    method: 'PATCH',
    body: '{"x":1}',
  });
  assert.equal(calls[1][1].id, 'one');
  assert.equal(calls[1][1].payload.body, '{"x":1}');
  assert.equal(await copyVirtual(VIRTUAL + '/download/test'), true);
  assert.deepEqual(calls.at(-1), [
    'copy_link',
    { id: 'one', relative: '/download/test' },
  ]);
});
