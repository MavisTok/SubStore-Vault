import test from 'node:test';
import assert from 'node:assert/strict';
import {
  VIRTUAL,
  relativeTarget,
  installTransport,
  copyVirtual,
  fetchSubscription,
  fetchIconCollection,
  previewDownload,
  resetActiveProfileCache,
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

test('local fetch uses the bound native profile and never sends a save request', async () => {
  resetActiveProfileCache();
  const calls = [];
  let active = 'a';
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        if (command === 'list_backends') return [{ id: active, isActive: true }];
        calls.push([command, args]);
        return { content: 'sample', nodeCount: 1 };
      },
    },
  };
  const url = 'https://source.test/sub?token=demo';
  assert.equal((await fetchSubscription(' ' + url, 'Custom')).nodeCount, 1);
  active = 'b';
  await fetchSubscription(url);
  assert.deepEqual(calls, [
    ['fetch_subscription', { id: 'a', url, ua: 'Custom' }],
    ['fetch_subscription', { id: 'a', url, ua: '' }],
  ]);
  resetActiveProfileCache();
});

test('preview reads the same virtual download or share URL as copy without navigation', async () => {
  resetActiveProfileCache();
  const calls = [];
  let status = 200;
  let body = '<script>plain text</script>';
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        if (command === 'list_backends') return [{ id: 'selected', isActive: true }];
        calls.push([command, args]);
        return { status, body, headers: {} };
      },
    },
  };
  for (const path of [
    '/download/%E6%B5%8B%E8%AF%95?target=SurgeMac&noFlow=true',
    '/download/collection/group?target=ClashMeta&prettyYaml=true&includeUnsupportedProxy=true',
    '/share/sub/demo?token=test&target=URI',
  ]) {
    assert.equal(await previewDownload(VIRTUAL + path), body);
    assert.deepEqual(calls.at(-1), ['proxy_request', { id: 'selected', payload: {
      method: 'GET', relativePathAndQuery: path, headers: {}, body: null,
    } }]);
    await copyVirtual(VIRTUAL + path);
    assert.deepEqual(calls.at(-1), ['copy_link', { id: 'selected', relative: path }]);
  }
  const length = calls.length;
  for (const bad of ['https://example.com/download/x', VIRTUAL + '/api/storage', VIRTUAL + '/download/x#fragment'])
    await assert.rejects(previewDownload(bad), /地址无效/);
  assert.equal(calls.length, length);
  status = 403;
  await assert.rejects(previewDownload(VIRTUAL + '/download/x'), /HTTP 403/);
  status = 200;
  body = '';
  await assert.rejects(previewDownload(VIRTUAL + '/download/x'), /没有可预览/);
  resetActiveProfileCache();
});

test('icon collection uses the dedicated native command with the selected backend', async () => {
  resetActiveProfileCache();
  const url = 'https://cdn.example/https://raw.githubusercontent.com/demo/set.json';
  const icons = [{ name: 'demo', url: 'https://cdn.example/demo.png' }];
  globalThis.window = {
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        if (command === 'list_backends') return [{ id: 'test', isActive: true }];
        assert.equal(command, 'fetch_icon_collection');
        assert.deepEqual(args, { id: 'test', url });
        return { icons };
      },
    },
  };
  assert.deepEqual(await fetchIconCollection(url), { icons });
  resetActiveProfileCache();
});
