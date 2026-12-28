import { test } from 'node:test';
import assert from 'node:assert/strict';
import { isStable, measureChat, readSummary } from '../chat/run.mjs';

const trend = (value) => ({ values: { count: 2, med: value, 'p(95)': value * 2, 'p(99)': value * 3, max: value * 4 } });

test('keeps the time until the answer apart from the time until others have it', () => {
  const result = readSummary({ metrics: { acknowledged_ms: trend(2), delivered_ms: trend(5), sent: { values: { count: 100 } }, failed: { values: { rate: 0.005 } } } }, 50);
  assert.deepEqual(result.acknowledgedMs, { count: 2, p50: 2, p95: 4, p99: 6, max: 8 });
  assert.equal(result.deliveredMs.p95, 10);
  assert.equal(result.historyMs, null);
  assert.equal(result.sentPerSecond, 2);
  assert.equal(result.failedPercent, 0.5);
  assert.equal(result.missing, 0);
});

test('stops growing when messages are late, lost or refused', () => {
  const level = (p95, more = {}) => ({ failedPercent: 0, missing: 0, disconnected: 0, deliveredMs: { p95 }, ...more });
  assert.equal(isStable(level(40), level(5)), true);
  assert.equal(isStable(level(60), level(5)), false);
  assert.equal(isStable(level(5, { missing: 1 }), level(5)), false);
  assert.equal(isStable(level(5, { disconnected: 1 }), level(5)), false);
  assert.equal(isStable(level(5, { failedPercent: 0.1 }), level(5)), false);
});

test('refuses more people than there are, and a scenario it does not know', async () => {
  const data = { people: [{}] };
  await assert.rejects(measureChat(data, { scenario: 'steady', clients: 2 }), /Prepare 2 people/);
  await assert.rejects(measureChat(data, { scenario: 'panic', clients: 1 }), /--scenario knows/);
});
