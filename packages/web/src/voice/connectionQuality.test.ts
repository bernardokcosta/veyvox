import { expect, it } from 'vitest';
import { rateConnection } from './connectionQuality';

it.each([
  [null, null, 'unknown'], [40, 0, 'excellent'], [40, null, 'excellent'], [120, 1, 'excellent'],
  [121, 0, 'good'], [40, 4, 'good'], [251, 0, 'poor'], [40, 4.1, 'poor'],
] as const)('rates %s ms and %s %% loss as %s', (rttMs, lossPercent, expected) => {
  expect(rateConnection({ rttMs, lossPercent })).toBe(expected);
});
