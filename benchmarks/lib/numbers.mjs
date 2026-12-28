// What is said about many numbers.

const ascending = (values) => [...values].sort((a, b) => a - b);

export function median(values) {
  if (values.length === 0) return null;
  const sorted = ascending(values);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/** The smallest one that at least `percent` of them do not exceed. */
export function percentile(values, percent) {
  if (values.length === 0) return null;
  return ascending(values)[Math.max(0, Math.ceil(values.length * percent / 100) - 1)];
}

export const round = (value, digits = 2) => (Number.isFinite(value) ? Number(value.toFixed(digits)) : null);

/** `{ p50, p95, p99, max, count }`, with `null` where there is nothing to say. */
export function summary(values, digits = 1) {
  return {
    count: values.length,
    p50: round(percentile(values, 50), digits),
    p95: round(percentile(values, 95), digits),
    p99: round(percentile(values, 99), digits),
    max: round(percentile(values, 100), digits),
  };
}

/** Every number in there by its path, such as `writeMs.p95`. */
export function flatten(value, path = '') {
  if (typeof value === 'number' || typeof value === 'boolean') return { [path]: Number(value) };
  if (value === null || typeof value !== 'object') return {};
  return Object.assign({}, ...Object.entries(value).map(([key, inner]) => flatten(inner, path ? `${path}.${key}` : key)));
}

/** The median and the range of each number over the rounds of a case. */
export function overRounds(rounds) {
  const flat = rounds.map((result) => flatten(result));
  const names = [...new Set(flat.flatMap((numbers) => Object.keys(numbers)))];
  return Object.fromEntries(names.map((name) => {
    const values = flat.map((numbers) => numbers[name]).filter((value) => value !== undefined);
    return [name, { median: round(median(values)), min: round(Math.min(...values)), max: round(Math.max(...values)), rounds: values.length }];
  }));
}
