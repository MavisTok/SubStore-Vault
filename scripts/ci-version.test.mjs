import { test } from 'node:test';
import assert from 'node:assert/strict';
import { plan } from './ci-version.mjs';

test('first unified release ignores Apple and prerelease tags', () => {
  assert.deepEqual(plan('0.1.1', ['apple-v0.1.0', 'v0.1.0', 'v1.0.0-beta'], [], true),
    { version: '0.1.1', previous: 'v0.1.0', publish: true });
});

test('increments patches numerically and respects a higher source version', () => {
  assert.equal(plan('0.1.1', ['v0.1.10', 'v0.1.9'], [], true).version, '0.1.11');
  assert.equal(plan('0.2.0', ['v0.1.10'], [], true).version, '0.2.0');
});

test('rebuilding a published commit or manually building never publishes', () => {
  const tags = ['v0.1.1', 'v0.1.2'];
  assert.deepEqual(plan('0.1.1', tags, ['v0.1.2'], true),
    { version: '0.1.2', previous: 'v0.1.2', publish: false });
  assert.equal(plan('0.1.1', tags, [], false).publish, false);
});
