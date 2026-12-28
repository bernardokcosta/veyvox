import { createRequire } from 'node:module';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { followStableReleases } from './updateChannel';

// The provider electron-updater uses in the packaged app, without its Electron parts.
const desktopRequire = createRequire(path.resolve(__dirname, '../package.json'));
const updaterRequire = createRequire(desktopRequire.resolve('electron-updater'));
const { GitHubProvider } = updaterRequire('./providers/GitHubProvider.js') as {
  GitHubProvider: new (options: object, updater: object, runtime: object) => { getLatestVersion(): Promise<{ tag: string; version: string }> };
};
const semver = updaterRequire('semver') as { parse(version: string): object };

const RELEASES = '/bernardokcosta/veyvox/releases';

/** GitHub with a stable release and a newer pre-release; `/latest` never names a pre-release. */
function github(stable: string, prerelease: string): { request(options: { path: string }): Promise<string>; paths: string[] } {
  const entry = (version: string): string =>
    `<entry><title>${version}</title><link rel="alternate" href="https://github.com${RELEASES}/tag/v${version}"/><content>Notes</content></entry>`;
  const paths: string[] = [];

  return {
    paths,
    async request(options) {
      paths.push(options.path);
      if (options.path === `${RELEASES}.atom`) {
        return `<feed>${entry(prerelease)}${entry(stable)}</feed>`;
      }
      if (options.path === `${RELEASES}/latest`) {
        return JSON.stringify({ tag_name: `v${stable}` });
      }

      const manifest = new RegExp(`^${RELEASES}/download/v(.+)/latest\\.yml$`).exec(options.path);
      if (!manifest) {
        throw new Error(`Unexpected request: ${options.path}`);
      }
      return `version: ${manifest[1]}\nfiles: []\n`;
    },
  };
}

async function offeredTo(installed: string, executor: ReturnType<typeof github>): Promise<string> {
  // The defaults electron-updater gives an app of this version.
  const updater = { allowPrerelease: installed.includes('-'), allowDowngrade: false, channel: null, currentVersion: semver.parse(installed) };
  followStableReleases(updater);

  const provider = new GitHubProvider({ provider: 'github', owner: 'bernardokcosta', repo: 'veyvox' }, updater,
    { executor, platform: 'win32', isUseMultipleRangeRequest: true });
  return (await provider.getLatestVersion()).version;
}

describe('the releases an installed app is offered', () => {
  it('a stable app sees the latest stable release while a beta is published', async () => {
    const server = github('1.18.8', '1.19.0-beta-1');
    expect(await offeredTo('1.18.7', server)).toBe('1.18.8');
    expect(server.paths).toContain(`${RELEASES}/download/v1.18.8/latest.yml`);
  });

  it('a beta sees the final version once it is the latest release', async () => {
    expect(await offeredTo('1.19.0-beta-1', github('1.19.0', '1.19.0-beta-1'))).toBe('1.19.0');
  });

  it('a beta is not told about another beta', async () => {
    expect(await offeredTo('1.19.0-beta-1', github('1.18.7', '1.19.0-beta-2'))).toBe('1.18.7');
  });
});
