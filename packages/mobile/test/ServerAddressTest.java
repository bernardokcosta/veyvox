package io.github.bernardokcosta.veyvox;

public final class ServerAddressTest {
    public static void main(String[] args) {
        expect("https://chat.example", ServerAddress.parse(" Chat.Example:443/invite/smoke?x=1 "));
        expect("https://chat.example:8443", ServerAddress.parse("https://CHAT.EXAMPLE:8443/channels"));
        expect("http://127.0.0.1:38450", ServerAddress.parse("http://127.0.0.1:38450/"));
        expect("http://[::1]:1234", ServerAddress.parse("http://[::1]:1234"));
        expect("https://xn--caf-dma.example", ServerAddress.parse("https://caf\u00e9.example"));

        for (String value : new String[] {
            "", "https://", "https://someone@chat.example", "https://@chat.example",
            "https://chat.example\\@other.example", "https://chat.example:65536", "https://chat.example:",
            "https://chat.example\n", "https://chat.example:0", "javascript:alert(1)", "file:///tmp/app",
            "https://chat.example%40other.example", "https://[fe80::1%25eth0]"
        }) {
            expect(null, ServerAddress.parse(value));
        }

        String origin = "https://chat.example";
        expect(true, ServerAddress.matches(origin, "https://CHAT.EXAMPLE:443/channels/1"));
        for (String url : new String[] {
            "http://chat.example", "https://chat.example.other", "https://chat.example:444",
            "https://chat.example@other.example", "https://user@chat.example", "blob:https://chat.example/some-id",
            "about:blank", "/channels/1", null
        }) {
            expect(false, ServerAddress.matches(origin, url));
        }
        System.out.println("Android instance origin tests passed");
    }

    private static void expect(Object expected, Object actual) {
        if (!java.util.Objects.equals(expected, actual)) {
            throw new AssertionError("Expected " + expected + ", received " + actual);
        }
    }
}
