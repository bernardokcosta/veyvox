package io.github.bernardokcosta.veyvox;

public final class ServerAddressTest {
    public static void main(String[] args) {
        expect("https://chat.example", ServerAddress.parse(" Chat.Example:443/invite/smoke?x=1 "));
        expect("https://chat.example:8443", ServerAddress.parse("https://CHAT.EXAMPLE:8443/channels"));
        expect("http://127.0.0.1:38450", ServerAddress.parse("http://127.0.0.1:38450/"));
        expect("http://[::1]:1234", ServerAddress.parse("http://[::1]:1234"));
        expect("http://[::1]:1234", ServerAddress.parse("http://[0:0:0:0:0:0:0:1]:1234"));
        expect("https://xn--strae-oqa.example", ServerAddress.parse("https://xn--strae-oqa.example"));
        expect("https://chat.example", ServerAddress.parse("https://chat.example\n"));

        for (String value : new String[] {
            "", "https://", "https://someone@chat.example", "https://@chat.example",
            "https://chat.example\\@other.example", "https://chat.example:65536", "https://chat.example:",
            "https://chat.\nexample", "https://chat.example:0", "javascript:alert(1)", "file:///tmp/app",
            "https://chat.example%40other.example", "https://[fe80::1%25eth0]", "https://stra\u00dfe.example",
            "https://caf\u00e9.example", "http://0177.0.0.1", "http://0x7f000001", "http://2130706433"
        }) {
            expect(null, ServerAddress.parse(value));
        }

        String origin = "https://chat.example";
        expect(true, ServerAddress.matches(origin, "https://CHAT.EXAMPLE:443/channels/1"));
        expect(true, ServerAddress.matches("http://[::1]:1234", "http://[0:0:0:0:0:0:0:1]:1234/channels"));
        expect(true, ServerAddress.allowsDocument(origin, "https://chat.example/login", "GET"));
        expect(false, ServerAddress.allowsDocument(origin, "https://chat.example/login", "POST"));
        expect(false, ServerAddress.allowsDocument(origin, "https://another.example/", "GET"));
        for (String url : new String[] {
            "http://chat.example", "https://chat.example.other", "https://chat.example:444",
            "https://chat.example@other.example", "https://user@chat.example", "blob:https://chat.example/some-id",
            "about:blank", "/channels/1", null
        }) {
            expect(false, ServerAddress.matches(origin, url));
        }
        PageReadiness page = new PageReadiness();
        page.finished = true;
        expect(false, page.ready());
        page.visible = true;
        expect(true, page.ready());
        page.reset();
        page.visible = true;
        expect(false, page.ready());
        page.finished = true;
        expect(true, page.ready());
        System.out.println("Android instance origin tests passed");
    }

    private static void expect(Object expected, Object actual) {
        if (!java.util.Objects.equals(expected, actual)) {
            throw new AssertionError("Expected " + expected + ", received " + actual);
        }
    }
}
