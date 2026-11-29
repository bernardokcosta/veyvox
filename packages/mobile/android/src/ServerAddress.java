package io.github.bernardokcosta.veyvox;

import java.net.IDN;
import java.net.URI;
import java.net.URISyntaxException;
import java.util.Locale;

final class ServerAddress {
    private ServerAddress() {}

    static String parse(String input) {
        if (input == null) return null;
        String address = input.trim();
        return origin(address.contains("://") ? address : "https://" + address, input);
    }

    static boolean matches(String selectedOrigin, String url) {
        return selectedOrigin != null && selectedOrigin.equals(origin(url, url));
    }

    static boolean isSecureMediaOrigin(String origin) {
        if (origin == null) return false;
        if (origin.startsWith("https://")) return true;
        if (!origin.startsWith("http://")) return false;
        String host = URI.create(origin).getHost();
        return "localhost".equals(host) || "127.0.0.1".equals(host) || "[::1]".equals(host);
    }

    private static String origin(String url, String original) {
        if (url == null || original.chars().anyMatch(Character::isISOControl)) return null;
        try {
            URI uri = new URI(url);
            String scheme = uri.getScheme();
            if (!"https".equalsIgnoreCase(scheme) && !"http".equalsIgnoreCase(scheme)) return null;
            scheme = scheme.toLowerCase(Locale.ROOT);
            String authority = uri.getRawAuthority();
            if (authority == null || authority.indexOf('@') >= 0 || authority.indexOf('%') >= 0
                || authority.endsWith(":")) return null;

            if (uri.getHost() == null && authority.chars().anyMatch(cp -> cp > 127)) {
                int colon = authority.lastIndexOf(':');
                String host = colon < 0 ? authority : authority.substring(0, colon);
                String suffix = colon < 0 ? "" : authority.substring(colon);
                uri = new URI(scheme + "://" + IDN.toASCII(host, IDN.USE_STD3_ASCII_RULES) + suffix);
            }
            String host = uri.getHost();
            int port = uri.getPort();
            if (host == null || port == 0 || port > 65535) return null;
            boolean defaultPort = port < 0 || ("https".equals(scheme) ? port == 443 : port == 80);
            return scheme + "://" + host.toLowerCase(Locale.ROOT) + (defaultPort ? "" : ":" + port);
        } catch (URISyntaxException | IllegalArgumentException invalid) {
            return null;
        }
    }
}
