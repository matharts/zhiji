import assert from 'node:assert/strict';
import test from 'node:test';

test('merge checks verification', () => {
  assert.fail('Expected failure in the temporary PR #87 merge gate probe.');
});
