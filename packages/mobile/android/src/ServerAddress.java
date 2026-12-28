package io.github.bernardokcosta.veyvox;

import java.net.InetAddress;
import java.net.URI;
import java.net.URISyntaxException;
import java.net.UnknownHostException;
import java.util.Locale;

final class ServerAddress {
    private ServerAddress() {}

    static String parse(String input) {
        if (input == null) return null;
        String address = input.trim();
        return origin(address.contains("://") ? address : "https://" + address);
    }

    static boolean matches(String selectedOrigin, String url) {
        return selectedOrigin != null && selectedOrigin.equals(origin(url));
    }

    static boolean allowsDocument(String selectedOrigin, String url, String method) {
        return ("GET".equals(method) || "HEAD".equals(method)) && matches(selectedOrigin, url);
    }

    static boolean isSecureMediaOrigin(String origin) {
        if (origin == null) return false;
        if (origin.startsWith("https://")) return true;
        if (!origin.startsWith("http://")) return false;
        String host = URI.create(origin).getHost();
        return "localhost".equals(host) || "127.0.0.1".equals(host) || "[::1]".equals(host);
    }

    private static String origin(String url) {
        if (url == null || url.chars().anyMatch(Character::isISOControl)) return null;
        try {
            URI uri = new URI(url);
            String scheme = uri.getScheme();
            if (!"https".equalsIgnoreCase(scheme) && !"http".equalsIgnoreCase(scheme)) return null;
            scheme = scheme.toLowerCase(Locale.ROOT);
            String authority = uri.getRawAuthority();
            // Java's IDNA-2003 conversion can choose a different hostname from
            // Chromium. Accept the ASCII or explicit punycode spelling only.
            if (authority == null || authority.indexOf('@') >= 0 || authority.indexOf('%') >= 0
                || authority.endsWith(":") || authority.chars().anyMatch(cp -> cp > 127)) return null;
            String host = uri.getHost();
            int port = uri.getPort();
            if (host == null || port == 0 || port > 65535) return null;
            host = host.toLowerCase(Locale.ROOT);
            if (host.startsWith("[")) {
                host = canonicalIpv6(host);
            } else {
                String name = host.endsWith(".") ? host.substring(0, host.length() - 1) : host;
                String last = name.substring(name.lastIndexOf('.') + 1);
                if (last.matches("[0-9]+|0x[0-9a-f]*")) {
                    String[] octets = name.split("\\.", -1);
                    if (octets.length != 4) return null;
                    for (String octet : octets) {
                        if (!octet.matches("0|[1-9][0-9]{0,2}") || Integer.parseInt(octet) > 255) return null;
                    }
                    host = name;
                }
            }
            boolean defaultPort = port < 0 || ("https".equals(scheme) ? port == 443 : port == 80);
            return scheme + "://" + host + (defaultPort ? "" : ":" + port);
        } catch (URISyntaxException | UnknownHostException | IllegalArgumentException invalid) {
            return null;
        }
    }

    private static String canonicalIpv6(String literal) throws UnknownHostException {
        // URI has already validated a bracketed IP literal; this never resolves
        // a hostname. Render its bytes with the same first-longest-run rule as Chromium.
        byte[] address = InetAddress.getByName(literal).getAddress();
        int[] groups = new int[8];
        if (address.length == 4) groups[5] = 0xffff; // Java unwraps IPv4-mapped IPv6.
        int firstGroup = 8 - address.length / 2;
        for (int i = 0; i < address.length; i += 2) {
            groups[firstGroup + i / 2] = (address[i] & 255) << 8 | (address[i + 1] & 255);
        }
        int start = -1;
        int count = 1;
        for (int i = 0; i < groups.length; i++) {
            if (groups[i] != 0) continue;
            int end = i + 1;
            while (end < groups.length && groups[end] == 0) end++;
            if (end - i > count) {
                start = i;
                count = end - i;
            }
            i = end - 1;
        }
        StringBuilder host = new StringBuilder("[");
        for (int i = 0; i < groups.length; i++) {
            if (i == start) {
                host.append("::");
                i += count - 1;
            } else {
                if (i != 0 && host.charAt(host.length() - 1) != ':') host.append(':');
                host.append(Integer.toHexString(groups[i]));
            }
        }
        return host.append(']').toString();
    }
}
