/**
 * The `TRUSTED_PROXY_HOPS` count as a Fastify `trustProxy` function.
 *
 * Fastify 5 removed the numeric `trustProxy` option: a number now fails
 * closed and trusts nothing (see `getTrustProxyFn` in fastify's
 * `lib/request.js`). The count is therefore expressed as a function with the
 * identical proxy-addr hop semantics the number used to carry: while walking
 * outward from the socket, the first `hops` entries are trusted and the walk
 * stops at the first untrusted one, whose address becomes `request.ip`.
 *
 * Both `index.ts` and the address tests build their Fastify instances from
 * this helper so production and the rate-limit keying tests cannot drift
 * apart. `hops` is already validated (non-negative integer, capped) by
 * `config.ts`, so this function takes it at face value.
 */
export function trustProxyFn(hops: number, addresses?: string): (address: string, hop: number) => boolean {
  if (!addresses) return (_address, hop) => hop < hops;
  const rules = addresses.split(',').map((entry) => {
    const rule = entry.trim();
    const [address = '', rawPrefix, extra] = rule.split('/');
    const family = isIP(address);
    const maximum = family === 4 ? 32 : 128;
    const prefix = rawPrefix === undefined ? maximum : Number(rawPrefix);
    const invalid = () => new Error(`Invalid TRUSTED_PROXY_ADDRESSES entry ${JSON.stringify(rule)}. Use a proxy IP or a bounded IPv4/IPv6 CIDR.`);
    if (!family || address.includes('%') || extra !== undefined
      || (rawPrefix !== undefined && !/^\d{1,3}$/.test(rawPrefix)) || prefix < 1 || prefix > maximum) {
      throw invalid();
    }
    const network = ipaddr.parse(address);
    if (network instanceof ipaddr.IPv6 && network.isIPv4MappedAddress()) {
      if (prefix <= 96) throw invalid();
      return { network: network.toIPv4Address(), prefix: prefix - 96 };
    }
    return { network, prefix };
  });
  return (address, hop) => {
    if (hop >= hops || !isIP(address) || address.includes('%')) return false;
    const peer = ipaddr.process(address);
    return rules.some(({ network, prefix }) => peer.kind() === network.kind() && peer.match(network, prefix));
  };
}
import { isIP } from 'node:net';
import ipaddr from 'ipaddr.js';
