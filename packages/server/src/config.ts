import { config as dotenvConfig } from 'dotenv';
import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';
import { isIPv4 } from 'net';

const __dirname = dirname(fileURLToPath(import.meta.url));

// The test suite never reads the checkout's `.env`. CI has none, so a value a
// developer keeps there (DOMAIN, REGISTRATION_OPEN, PORT) would make the same
// suite pass in CI and fail locally. Vitest's
// setup file (`test/setup-env.ts`) sets NODE_ENV and the keys the suite needs,
// and the native instance harness passes a child its whole environment
// explicitly, so under test everything comes from the process environment.
if (process.env.NODE_ENV !== 'test') {
  dotenvConfig({ path: resolve(__dirname, '../../../.env') });
}

function env(key: string, defaultValue?: string): string {
  const value = process.env[key] ?? defaultValue;
  if (value === undefined) {
    throw new Error(`Missing required environment variable: ${key}`);
  }
  return value;
}

function envOptional(key: string): string | undefined {
  return process.env[key] || undefined;
}

function envInt(key: string, defaultValue: number): number {
  const value = process.env[key];
  if (value === undefined) return defaultValue;
  const parsed = parseInt(value, 10);
  if (isNaN(parsed)) {
    throw new Error(`Environment variable ${key} must be a number, got: ${value}`);
  }
  return parsed;
}

function envBool(key: string, defaultValue: boolean): boolean {
  const value = process.env[key];
  if (value === undefined) return defaultValue;
  return value === 'true' || value === '1';
}

/**
 * A count, read strictly: a set value must be a non-negative integer and
 * nothing else. Unlike `envInt` this refuses `parseInt`'s leftovers ('2 hops',
 * '1.5', '-1') instead of silently taking the digits it recognises. A
 * security-shaped number that quietly becomes the default when it is mistyped
 * is the failure this guards against: the operator would be told nothing and
 * would run a setting they did not choose.
 *
 * A blank value is unset, which is `envOptional`'s rule and this file's
 * convention. Blank carries no number, so there is no choice
 * to discard, and `KEY=` is what an operator types to un-set a line: refusing
 * it would stop an instance booting over a gesture that means "I have no
 * opinion", which the default already covers.
 */
function envCount(key: string, defaultValue: number): number {
  const value = process.env[key];
  if (value === undefined || value.trim() === '') return defaultValue;
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) {
    throw new Error(
      `Environment variable ${key} must be a non-negative integer (0, 1, 2, ...), got: ${JSON.stringify(value)}`
    );
  }
  return Number(trimmed);
}

/** Where the server code of game plugins runs. A mistyped value must not quietly drop the containment. */
function readGamesPluginIsolation(): 'process' | 'inline' {
  const value = envOptional('GAMES_PLUGIN_ISOLATION') ?? 'process';
  if (value !== 'process' && value !== 'inline') {
    throw new Error(`GAMES_PLUGIN_ISOLATION must be "process" or "inline", got: ${JSON.stringify(value)}`);
  }
  return value;
}
const gamesPluginIsolation = readGamesPluginIsolation();

// Public base for native asset/invitation URLs behind the operator's proxy.
// Falls back to HTTPS DOMAIN (or localhost in development) in publicOrigin.ts.
const publicOrigin = envOptional('PUBLIC_ORIGIN');
if (publicOrigin !== undefined) {
  if (!/^https?:\/\//i.test(publicOrigin)) {
    throw new Error(
      `PUBLIC_ORIGIN must start with http:// or https:// — got: ${publicOrigin}`
    );
  }
}

// AGPL-3.0 § 13 "network-use source offer": users interacting over the network
// must be able to obtain the Corresponding Source of the *running* version.
// This fork carries changes ahead of upstream (Bot API), so the offer defaults
// to this fork's source. Operators with their own further fork MUST point
// BACKSPACE_SOURCE_URL at it so the offer stays accurate.
const UPSTREAM_SOURCE_URL = 'https://github.com/TheZwiss/backspace';
const FORK_SOURCE_URL = 'https://github.com/bernardokcosta/veyvox';
const sourceCodeUrl = envOptional('BACKSPACE_SOURCE_URL') ?? FORK_SOURCE_URL;
if (!/^https?:\/\//i.test(sourceCodeUrl)) {
  throw new Error(
    `BACKSPACE_SOURCE_URL must start with http:// or https:// — got: ${sourceCodeUrl}`
  );
}

// Short git SHA/tag of the running build, injected at Docker build time via the
// BACKSPACE_COMMIT build arg (see Dockerfile / deploy.sh). Null in local dev
// (no build step) — the § 13 offer still works via version + sourceCodeUrl.
const commit = envOptional('BACKSPACE_COMMIT') ?? null;

/**
 * The most hops any real deployment has. A CDN, in front of the operator's own
 * reverse proxy, in front of a tunnel daemon is three, so four is already one
 * more than the deepest topology this project has been asked about.
 *
 * The cap exists because the failure above it is silent. `TRUSTED_PROXY_HOPS=11`
 * as a slip of the finger for 1 trusts eleven hops, which on a one-proxy
 * instance means the whole forwarded chain, which is the `trustProxy: true`
 * behaviour this setting exists to remove. Nothing would look wrong: the
 * operator configured the thing, and the instance boots. A number that cannot
 * describe a real deployment is a typo, and it is refused the same way
 * '2 hops' is.
 *
 * The refusal cannot tell an operator to edit this file: most of them run the
 * published image and have no checkout. It states the cap and asks for the
 * topology instead, which is the thing we would need in order to raise it.
 */
const MAX_TRUSTED_PROXY_HOPS = 4;

/**
 * How many proxies in front of this app are trusted to have written
 * `X-Forwarded-For`, counted from the app outwards. It becomes Fastify's
 * `trustProxy` (see `index.ts`), and through it the source of `request.ip`.
 *
 * At 1, `request.ip` is the entry the nearest proxy appended, which is the
 * address that proxy actually saw. Anything a client writes into the header
 * sits further left and is ignored. `true`, which this was until it became a
 * count, trusts the whole chain and takes the left-most entry: whatever the
 * client cared to send.
 *
 * That matters because this address is what every rate limit in the app keys
 * on, the global one and the per-route ones (`docs/systems/api.md`, "Rate
 * limiting"). It is also what the request log
 * records as `remoteAddress`.
 *
 * **What an operator sets it to.** The number of proxies they actually run
 * in front of the app:
 *
 * - `1` (the default) for the bundled Caddy, an operator's own reverse
 *   proxy, or a tunnel daemon. Every deployment mode this repo ships is one
 *   hop.
 * - `2` for a CDN in front of their own proxy. Left at 1, the app sees the
 *   CDN's address and everyone behind it lands in one rate-limit bucket.
 * - `0` for nothing in front at all. That case is not cosmetic: at 1 a lone
 *   `X-Forwarded-For` entry cannot be told apart from a proxy's word, so a
 *   directly exposed instance left at 1 believes whatever a client sends. At
 *   0 the header is ignored and the socket address is used.
 *
 * Too low is a degradation (everyone behind the nearest proxy shares a
 * bucket); too high is a hole (the key goes back to the client). When in
 * doubt, too low.
 *
 * **It governs the address and nothing else.** The rest of the
 * `X-Forwarded-*` family is trusted or not, without following the count: at
 * any value of 1 or more, `request.protocol` and `request.hostname` come from
 * `X-Forwarded-Proto` and `X-Forwarded-Host` (the last entry, whatever the
 * number), and at 0 they come from the socket and the `Host` header. Raising
 * the count to 2 for a CDN therefore changes which address is billed and
 * leaves protocol and host exactly where they were. No route in this server
 * reads either of those two, which is what keeps that from mattering; a route
 * that starts building a URL from the request host would make it matter.
 *
 * Both ways of getting it wrong refuse to boot rather than resolving to
 * something the operator did not choose: a value that is not a non-negative
 * integer, and a value above `MAX_TRUSTED_PROXY_HOPS`. See
 * `docs/systems/web-security.md` section 9 and
 * `docs/systems/deployment.md`, "Server proxy-awareness".
 */
const trustedProxyHops = envCount('TRUSTED_PROXY_HOPS', 1);
if (trustedProxyHops > MAX_TRUSTED_PROXY_HOPS) {
  throw new Error(
    `TRUSTED_PROXY_HOPS is how many proxies in front of this app may be trusted to have written X-Forwarded-For, ` +
    `and it is what every rate limit keys on. Got ${trustedProxyHops}; the maximum is ${MAX_TRUSTED_PROXY_HOPS}. ` +
    `A CDN in front of your own reverse proxy in front of a tunnel is 3 hops, so if you meant 1 or 2 this is a typo. ` +
    `If your deployment really does have more than ${MAX_TRUSTED_PROXY_HOPS}, that is the limit to raise and not your ` +
    `setting: open an issue at ${UPSTREAM_SOURCE_URL}/issues describing the hops in front of this instance.`
  );
}

// The running version, read from this package's own manifest rather than kept
// as a second copy in the source. A hand-maintained constant is what let the
// reported version sit at 1.0.0 through two releases: it duplicated
// package.json and nothing made the two agree. Reading it means they cannot
// disagree. scripts/bump-version.mjs writes every manifest at once and
// test/version-consistency.test.ts fails if they drift apart.
//
// packages/server/package.json is present in the runtime image (Dockerfile
// copies it at the `runtime` stage), so this resolves in production as well as
// in development. Failing loudly is deliberate: the version is half of the
// AGPL-3.0 section 13 source offer, and an instance that cannot say which
// version it is running cannot make that offer accurately.
function readPackageVersion(): string {
  const manifestPath = resolve(__dirname, '../package.json');
  let raw: string;
  try {
    raw = readFileSync(manifestPath, 'utf8');
  } catch (err) {
    throw new Error(
      `Could not read ${manifestPath} to determine the running version: ${(err as Error).message}`
    );
  }

  const parsed: unknown = JSON.parse(raw);
  if (
    typeof parsed !== 'object' || parsed === null ||
    typeof (parsed as { version?: unknown }).version !== 'string' ||
    (parsed as { version: string }).version === ''
  ) {
    throw new Error(`${manifestPath} has no usable "version" field.`);
  }

  return (parsed as { version: string }).version;
}

const version = readPackageVersion();

/**
 * bcrypt cost for new password hashes. 12 in every deployment. Under the test
 * suite (NODE_ENV=test, set by vitest's setup file and by the two-instance
 * harness for its children) it is bcrypt's minimum, 4: at 12 each hash or
 * compare takes about 300 ms, so cases that hash a few times timed out under
 * a loaded full-suite run (#326). Not an environment variable on purpose: no
 * deployment should be able to lower it. `bcrypt.compare` reads the cost from
 * the stored hash, so hashes made at either cost verify everywhere.
 */
const passwordHashCost = process.env.NODE_ENV === 'test' ? 4 : 12;

/**
 * Prometheus metrics (utils/metrics.ts): off unless METRICS_PORT is set, and
 * then on this machine only. A listener other machines can reach must carry a
 * real token, so anything weaker refuses to boot instead of publishing the
 * numbers to whoever finds the port.
 */
const METRICS_TOKEN_MIN_LENGTH = 32;

function readMetricsConfig(): { port: number; host: string; token: string | undefined } | null {
  const port = envCount('METRICS_PORT', 0);
  if (port === 0) return null;
  if (port > 65535) throw new Error(`METRICS_PORT must be a port number (1-65535), got: ${port}`);
  if (port === envInt('PORT', 3000)) {
    throw new Error('METRICS_PORT must differ from PORT: metrics never share the listener your reverse proxy exposes.');
  }
  const host = envOptional('METRICS_HOST')?.trim() || '127.0.0.1';
  const token = envOptional('METRICS_TOKEN')?.trim() || undefined;
  const loopback = host === 'localhost' || host === '::1' || (isIPv4(host) && host.startsWith('127.'));
  if (!loopback && (token?.length ?? 0) < METRICS_TOKEN_MIN_LENGTH) {
    throw new Error(
      `METRICS_HOST=${host} can be reached from other machines, so METRICS_TOKEN must be set to at least ` +
      `${METRICS_TOKEN_MIN_LENGTH} characters. Generate one with: openssl rand -hex 32`
    );
  }
  return { port, host, token };
}

const dbPath = env('DB_PATH', resolve(__dirname, '../../../data/backspace.db'));
const dataDir = dirname(dbPath);

export const config = {
  port: envInt('PORT', 3000),
  host: env('HOST', '0.0.0.0'),
  jwtSecret: env('JWT_SECRET'),
  jwtExpiresIn: env('JWT_EXPIRES_IN', '30d'),
  passwordHashCost,
  domain: envOptional('DOMAIN'),
  publicOrigin,
  version,
  sourceCodeUrl,
  commit,

  trustedProxyHops,
  trustedProxyAddresses: envOptional('TRUSTED_PROXY_ADDRESSES'),

  livekit: {
    url: envOptional('LIVEKIT_URL'),
    apiKey: envOptional('LIVEKIT_API_KEY'),
    apiSecret: envOptional('LIVEKIT_API_SECRET'),
  },

  uploadDir: env('UPLOAD_DIR', resolve(__dirname, '../../../data/uploads')),
  tusUploadDir: resolve(env('UPLOAD_DIR', resolve(__dirname, '../../../data/uploads')), '.tus'),
  tusExpirationMs: envInt('TUS_EXPIRATION_HOURS', 24) * 60 * 60 * 1000,
  tusStragglerSweepMs: envInt('TUS_STRAGGLER_SWEEP_HOURS', 48) * 60 * 60 * 1000,
  dbPath,
  maxUploadSize: envInt('MAX_UPLOAD_SIZE', 104857600),
  maxStickerSize: envInt('MAX_STICKER_SIZE', 5242880),
  registrationOpen: envBool('REGISTRATION_OPEN', true),

  games: {
    dataDir: process.env.GAMES_DATA_DIR || resolve(dataDir, 'games'),
    defaultJunoManifestUrl:
      process.env.DEFAULT_JUNO_MANIFEST_URL ??
      (process.env.NODE_ENV === 'test'
        ? ''
        : 'https://raw.githubusercontent.com/bernardokcosta/Juno/main/manifest.json'),
    defaultJolfManifestUrl:
      process.env.DEFAULT_JOLF_MANIFEST_URL ??
      (process.env.NODE_ENV === 'test'
        ? ''
        : 'https://raw.githubusercontent.com/bernardokcosta/Jolf/main/manifest.json'),
    autoUpdateIntervalMs: Number(process.env.GAMES_AUTO_UPDATE_INTERVAL_MS) || 6 * 60 * 60 * 1000,
    allowLoopbackDev: process.env.NODE_ENV !== 'production',
    isolation: gamesPluginIsolation,
    /** Below 32 MiB a plugin process does not even start. */
    memoryMb: Math.max(32, envCount('GAMES_PLUGIN_MEMORY_MB', 128)),
  },

  updates: {
    /**
     * Whether the admin Updates panel may look up the newest release.
     *
     * There is no background poller anywhere in the server. The lookup happens
     * only while a signed-in admin has that panel open and the cache is cold,
     * so an instance whose admin never opens it never contacts github.com. This
     * switch exists for airgapped deployments and for operators who want the
     * guarantee rather than the behaviour.
     */
    checkEnabled: envBool('BACKSPACE_UPDATE_CHECK', true),
    /**
     * prebuilt | source | undefined. install.sh records this after its
     * pull-or-build decision resolves. Undefined on installs that predate it,
     * which the panel reports as unknown rather than guessing.
     */
    installChannel: envOptional('BACKSPACE_INSTALL_CHANNEL'),
  },
  /**
   * Whether browsers may subscribe to Web Push (docs/systems/push.md). A push
   * goes through the browser vendor's service, so an operator who wants no such
   * traffic turns it off here; stored subscriptions are then deleted at boot.
   */
  webPushEnabled: envBool('WEB_PUSH_ENABLED', true),
  backup: {
    dir: envOptional('BACKUP_DIR') ?? resolve(dirname(env('DB_PATH', resolve(__dirname, '../../../data/backspace.db'))), 'backups'),
    intervalHours: envInt('BACKUP_INTERVAL_HOURS', 24),
    keepScheduled: envInt('BACKUP_KEEP_SCHEDULED', 7),
    keepPreMigration: envInt('BACKUP_KEEP_PREMIGRATION', 5),
    keepManual: envInt('BACKUP_KEEP_MANUAL', 10),
    offsiteCmd: envOptional('BACKUP_OFFSITE_CMD'),
    disabled: envBool('BACKUP_DISABLED', false),
  },
  /** Null while metrics are off. */
  metrics: readMetricsConfig(),
} as const;

if (config.jwtSecret.length < 32) {
  throw new Error(
    `JWT_SECRET must be at least 32 characters (got ${config.jwtSecret.length}). ` +
    `Generate one with: openssl rand -hex 32`
  );
}
