// The database through the writer and the readers of the server itself.
import { copyData } from './lib/data.mjs';
import { watchComputer } from './lib/environment.mjs';
import { askHelper } from './lib/programs.mjs';

export async function measureDatabase(data, { warmup, seconds }) {
  const copy = copyData(data);
  try {
    const howBusy = watchComputer();
    const result = await askHelper(['database', copy.directory, warmup, seconds], data.secret);
    const { bad_change_harms_no_other: isIsolated, backup_can_be_restored: isRestorable, messages } = result.checks;
    if (!isIsolated || !isRestorable || !messages.isRight) throw new Error(`The database is wrong: ${JSON.stringify(result.checks)}`);
    return { ...result, computerBusyPercent: howBusy() };
  } finally {
    await copy.remove();
  }
}
