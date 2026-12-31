import java.awt.Color;
import java.awt.Font;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.net.InetAddress;
import java.net.http.HttpClient;
import java.nio.charset.Charset;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyStore;
import java.sql.DriverManager;
import java.time.Month;
import java.time.ZoneId;
import java.time.format.TextStyle;
import java.util.Hashtable;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import javax.imageio.ImageIO;
import javax.naming.directory.InitialDirContext;
import javax.net.ssl.KeyManagerFactory;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLServerSocket;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.TrustManagerFactory;
import javax.script.ScriptEngineManager;
import javax.xml.parsers.DocumentBuilderFactory;
import javax.xml.transform.TransformerFactory;

/**
 * Uses what a sidecar and its plugins need of Java, above all what nothing but a name leads to: jlink leaves
 * such parts out without a word, and a plugin would find out. Run by sidecar_runtime.py with the runtime that
 * is to be shipped, in the sidecar's folder: RuntimeCheck <key store with an elliptic curve key> <empty folder>.
 */
public class RuntimeCheck {
    private static final char[] PASSWORD = "changeit".toCharArray();

    private interface Use {
        Object run() throws Exception;
    }

    private static boolean isWhole = true;

    public static void main(String[] arguments) {
        for (String version : List.of("TLSv1.3", "TLSv1.2")) {
            for (String curve : List.of("x25519", "secp384r1")) {
                check(version + " with " + curve, () -> handshake(new File(arguments[0]), version, curve));
            }
        }
        check("trusted certificates", () -> {
            KeyStore store = KeyStore.getInstance(System.getProperty("os.name").startsWith("Windows") ? "Windows-ROOT" : "JKS");
            store.load(null, null);
            return !(store.getProvider().getName().equals("SunMSCAPI") && store.size() == 0);
        });
        for (String name : List.of("windows-1256", "ISO-8859-6", "windows-1251", "windows-1254", "GB18030", "Big5", "Shift_JIS", "EUC-KR", "x-MacArabic")) {
            check(name, () -> Charset.forName(name).newDecoder() != null);
        }
        check("SQLite", () -> {
            try (var connection = DriverManager.getConnection("jdbc:sqlite::memory:"); var rows = connection.createStatement().executeQuery("select 40 + 2")) {
                return rows.next() && rows.getInt(1) == 42;
            }
        });
        check("Skia", () -> {
            var surface = org.jetbrains.skia.Surface.Companion.makeRasterN32Premul(8, 8);
            surface.getCanvas().clear(0xff102030);
            return surface.makeImageSnapshot().getWidth() == 8;
        });
        check("scripts", () -> {
            var context = org.mozilla.javascript.Context.enter();
            context.setInterpretedMode(true);
            return new ScriptEngineManager().getEngineFactories() != null && context.evaluateString(context.initStandardObjects(), "'' + (40 + 2)", "check", 1, null).equals("42");
        });
        check("pictures and fonts", RuntimeCheck::drawing);
        check("names of months and time zones", () -> !Month.MAY.getDisplayName(TextStyle.FULL, Locale.of("ar")).equals("May")
            && !ZoneId.of("Asia/Tokyo").getDisplayName(TextStyle.FULL, Locale.FRENCH).equals("Asia/Tokyo"));
        check("DNS", () -> new InitialDirContext(new Hashtable<>(Map.of("java.naming.factory.initial", "com.sun.jndi.dns.DnsContextFactory", "java.naming.provider.url", "dns://127.0.0.1"))) != null);
        check("ZIP file systems", () -> {
            try (var zip = FileSystems.newFileSystem(Path.of(arguments[1], "check.zip"), Map.of("create", "true"))) {
                return Files.writeString(zip.getPath("/a.txt"), "text") != null;
            }
        });
        check("XML", () -> {
            var document = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(new ByteArrayInputStream("<a/>".getBytes()));
            return document.getDocumentElement().getTagName().equals("a") && TransformerFactory.newInstance().newTransformer() != null;
        });
        check("Java's HTTP client", () -> HttpClient.newHttpClient() != null);
        check("Kerberos", () -> org.ietf.jgss.GSSManager.getInstance().getMechs().length > 0);
        check("the rest", () -> Class.forName("sun.misc.Unsafe") != null && Class.forName("jdk.dynalink.Operation") != null
            && javax.lang.model.SourceVersion.latest() != null && java.lang.management.ManagementFactory.getMemoryMXBean() != null
            && Class.forName("java.lang.instrument.Instrumentation") != null && Class.forName("java.util.prefs.Preferences", false, null) != null);
        System.exit(isWhole ? 0 : 1);
    }

    private static void check(String name, Use use) {
        Object outcome;
        try {
            outcome = use.run();
        } catch (Throwable failure) {
            outcome = failure;
        }
        if (Boolean.TRUE.equals(outcome)) return;
        isWhole = false;
        System.out.println("does not work: " + name + ": " + outcome);
    }

    /** A connection to this process itself, with a certificate and a key exchange on elliptic curves. */
    private static boolean handshake(File keys, String version, String curve) throws Exception {
        KeyStore store = KeyStore.getInstance(keys, PASSWORD);
        KeyManagerFactory own = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
        own.init(store, PASSWORD);
        TrustManagerFactory trusted = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
        trusted.init(store);
        SSLContext context = SSLContext.getInstance("TLS");
        context.init(own.getKeyManagers(), trusted.getTrustManagers(), null);
        InetAddress here = InetAddress.getLoopbackAddress();
        try (var server = (SSLServerSocket) context.getServerSocketFactory().createServerSocket(0, 1, here)) {
            server.setSoTimeout(10_000);
            var answered = CompletableFuture.supplyAsync(() -> {
                try (var socket = server.accept()) {
                    socket.getOutputStream().write(socket.getInputStream().read());
                    return true;
                } catch (Exception failure) {
                    throw new IllegalStateException(failure);
                }
            });
            try (var socket = (SSLSocket) context.getSocketFactory().createSocket(here, server.getLocalPort())) {
                socket.setSoTimeout(10_000);
                var parameters = socket.getSSLParameters();
                parameters.setProtocols(new String[] {version});
                // The certificate's own curve must be allowed as well.
                parameters.setNamedGroups(new String[] {curve, "secp256r1"});
                socket.setSSLParameters(parameters);
                socket.getOutputStream().write(42);
                boolean isElliptic = version.equals("TLSv1.3") || socket.getSession().getCipherSuite().startsWith("TLS_ECDHE_ECDSA_");
                return socket.getInputStream().read() == 42 && answered.get() && isElliptic && socket.getSession().getProtocol().equals(version);
            }
        }
    }

    private static boolean drawing() throws Exception {
        var picture = new BufferedImage(40, 20, BufferedImage.TYPE_INT_RGB);
        var pen = picture.createGraphics();
        pen.setColor(Color.WHITE);
        pen.setFont(new Font(Font.SANS_SERIF, Font.PLAIN, 12));
        pen.drawString("abc", 2, 15);
        var file = new ByteArrayOutputStream();
        boolean isWritten = ImageIO.write(picture, "png", file) && ImageIO.write(picture, "jpg", new ByteArrayOutputStream());
        var again = ImageIO.read(new ByteArrayInputStream(file.toByteArray()));
        return isWritten && again.getWidth() == 40 && pen.getFontMetrics().stringWidth("abc") > 0;
    }
}
