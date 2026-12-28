// The report about a game, from files that were captured by hand. See README.md.
import fs from 'node:fs';
import { describeEnvironment } from '../lib/environment.mjs';
import { round } from '../lib/numbers.mjs';
import { buildReport } from '../lib/report.mjs';
import { describePair, measureRun, pairUp, readFrameTimes, readReceived, summarize } from './presentmon.mjs';

function readFile(file, read) {
  try {
    return read(fs.readFileSync(file, 'utf8'));
  } catch (error) {
    throw new Error(`${file}: ${error.message}`, { cause: error });
  }
}

export function measureGame({ gpu = 'unspecified GPU', codec = 'unspecified codec', process: program, receiver }, files) {
  const recordings = receiver?.split(',') ?? [];
  const pairs = pairUp(files);
  if (recordings.length > 0 && recordings.length !== pairs.length) throw new Error('--receiver needs a recording for each pair');
  const measure = (file) => readFile(file, (text) => measureRun(readFrameTimes(text, program)));
  const [group] = summarize(pairs.map(({ baseline, share }, index) => ({
    gpu, codec, baseline: measure(baseline), share: measure(share),
    received: recordings[index] ? readFile(recordings[index], readReceived) : undefined,
  })));

  console.log(`${gpu}, ${codec}: ${round(group.medianLoss, 1)} % fewer frames in the middle, ${round(group.worstLoss, 1)} % at worst, ${group.pairsOverTarget} of ${group.runs.length} pairs over the target. Target ${group.verdict}.`);
  return buildReport({
    benchmark: 'game',
    environment: describeEnvironment({ network: 'see the settings' }),
    settings: { gpu, codec, program: program ?? 'the only one', verdict: group.verdict, medianLossPercent: round(group.medianLoss), worstLossPercent: round(group.worstLoss), pairsOverTarget: group.pairsOverTarget },
    cases: [{ name: `${gpu}, ${codec}`, rounds: group.runs.map(describePair) }],
    limits: group.verdict.startsWith('inconclusive') ? [`The target is ${group.verdict}.`] : [],
  });
}
