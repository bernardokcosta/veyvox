// What can be said on the command line, and what is meant without it.

export const USAGE = `node benchmarks/bench.mjs <command> [--option value]

  prepare   --data <new directory>  makes people, channels and messages
  database  --data <directory>      the database under load
  chat      --data <directory>      connections and messages, needs k6
  calls     --data <directory>      voice and video between real browsers
  recovery  --data <directory>      what people hear when a media worker ends
  game      <without.csv> <with.csv> …   what sharing the screen costs a game
  compare   <before.json> <after.json>
  clean     --data <directory>      removes what prepare made

benchmarks/README.md has all options.`;

/** Numbers of each command: `[usual value, smallest]`. */
export const NUMBERS = {
  prepare: { people: [100, 1], channels: [20, 1], messages: [50_000, 0], seed: [1, 0] },
  database: { warmup: [5, 0], seconds: [30, 1], rounds: [3, 1] },
  chat: { warmup: [60, 0], seconds: [300, 1], rounds: [3, 1], every: [5, 1], history: [15, 1], waves: [5, 1] },
  calls: { warmup: [60, 0], seconds: [300, 1], rounds: [3, 1], port: [50_000, 1] },
  recovery: { warmup: [10, 0], failures: [20, 1], pause: [10, 0], rounds: [1, 1], port: [50_000, 1] },
};

export function readNumber(name, text, smallest) {
  const value = Number(text);
  if (text === '' || !Number.isFinite(value) || value < smallest) throw new Error(`--${name} must be a number from ${smallest} on, not ${text}`);
  return value;
}

export function readNumbers(options, numbers) {
  return Object.fromEntries(Object.entries(numbers).map(([name, [usual, smallest]]) => (
    [name, options[name] === undefined ? usual : readNumber(name, options[name], smallest)])));
}

const numbers = (options, name, usual, smallest) => (options[name] ?? String(usual)).split(',').map((text) => readNumber(name, text, smallest));

const SENDS = ['voice', 'camera', 'screen'];
function sends(options) {
  const all = (options.sends ?? 'voice').split(',');
  for (const kind of all.flatMap((one) => one.split('+'))) {
    if (!SENDS.includes(kind)) throw new Error(`--sends knows ${SENDS.join(', ')}, and camera+screen`);
  }
  return all;
}

/** Options that take several values, `2,5,10`. Each combination is a case. */
export const LISTS = {
  chat: (options) => ({ clients: numbers(options, 'clients', 100, 1) }),
  calls: (options) => ({
    people: numbers(options, 'people', 2, 2),
    rooms: numbers(options, 'rooms', 1, 1),
    workers: numbers(options, 'workers', 1, 1),
    sends: sends(options),
    loss: numbers(options, 'loss', 0, 0),
    delay: numbers(options, 'delay', 0, 0),
    jitter: numbers(options, 'jitter', 0, 0),
    kbps: numbers(options, 'kbps', 0, 0),
  }),
};

/** `{ a: [1, 2], b: [3] }` as `[{ shown: { a: 1, b: 3 } }, { shown: { a: 2, b: 3 } }]`. */
export function combinations(lists) {
  return Object.entries(lists)
    .reduce((cases, [name, values]) => cases.flatMap((one) => values.map((value) => ({ ...one, [name]: value }))), [{}])
    .map((shown) => ({ shown }));
}
