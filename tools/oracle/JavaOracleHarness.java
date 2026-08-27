import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.time.Instant;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.TimeZone;

/** Minimal dependency-free deterministic bootstrap; it deliberately does not call unbuilt java-tron APIs. */
public final class JavaOracleHarness {
  private static final BigInteger P = new BigInteger("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEFFFFFC2F", 16);
  private static final BigInteger N = new BigInteger("FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFEBAAEDCE6AF48A03BBFD25E8CD0364141", 16);
  private static final BigInteger GX = new BigInteger("79BE667EF9DCBBAC55A06295CE870B07029BFCDB2DCE28D959F2815B16F81798", 16);
  private static final BigInteger GY = new BigInteger("483ADA7726A3C4655DA4FBFC0E1108A8FD17B448A68554199C47D08FFB10D4B8", 16);

  private record Point(BigInteger x, BigInteger y, boolean infinity) {}

  public static void main(String[] args) {
    try {
      run(args);
    } catch (IllegalArgumentException | ArithmeticException error) {
      die("invalid deterministic input");
    } catch (Exception error) {
      die("oracle execution failed");
    }
  }

  private static void run(String[] args) throws Exception {
    if (args.length < 4) die("expected CLOCK_MILLIS SEED LABEL... arguments");
    long clock = Long.parseLong(args[0]);
    String seed = args[1];
    if (!Instant.ofEpochMilli(clock).toString().equals(System.getProperty("oracle.clock"))) die("fixed clock property mismatch");
    if (!seed.equals(System.getProperty("oracle.seed"))) die("fixed seed property mismatch");
    if (!"UTC".equals(TimeZone.getDefault().getID())) die("timezone is not UTC");
    if (!Locale.ROOT.equals(Locale.getDefault())) die("locale is not ROOT");
    if (!"UTF-8".equalsIgnoreCase(System.getProperty("file.encoding"))) die("file encoding is not UTF-8");

    int major = javaMajor(System.getProperty("java.specification.version"));
    if (major != 17) die("unsupported Java major " + major + "; required 17");
    List<String> keys = new ArrayList<>();
    for (int i = 2; i < args.length; i++) {
      String label = args[i];
      byte[] scalarBytes = sha256((seed + ":" + label).getBytes(StandardCharsets.UTF_8));
      BigInteger scalar = new BigInteger(1, scalarBytes);
      if (scalar.signum() <= 0 || scalar.compareTo(N) >= 0) die("derived secp256k1 scalar is out of range for " + label);
      Point pub = multiply(new Point(GX, GY, false), scalar);
      byte[] compressed = concat(new byte[] {(byte) (pub.y.testBit(0) ? 3 : 2)}, fixed(pub.x));
      byte[] uncompressed = concat(new byte[] {4}, fixed(pub.x), fixed(pub.y));
      keys.add("{\"label\":\"" + quote(label) + "\",\"public_key_compressed\":\"" + hex(compressed)
          + "\",\"public_key_uncompressed\":\"" + hex(uncompressed) + "\",\"public_key_sha256\":\""
          + hex(sha256(uncompressed)) + "\"}");
    }
    String vendor = System.getProperty("java.vendor");
    String version = System.getProperty("java.version");
    String vm = System.getProperty("java.vm.name");
    String arch = System.getProperty("os.arch");
    System.out.print("{\"fixture\":{\"clock_unix_millis\":" + clock + ",\"keys\":[" + String.join(",", keys)
        + "]},\"runtime\":{\"architecture\":\"" + quote(arch) + "\",\"java_major\":" + major
        + ",\"java_vendor\":\"" + quote(vendor) + "\",\"java_version\":\"" + quote(version)
        + "\",\"vm_name\":\"" + quote(vm) + "\"}}\n");
  }

  private static Point multiply(Point p, BigInteger k) {
    Point result = new Point(BigInteger.ZERO, BigInteger.ZERO, true);
    Point addend = p;
    while (k.signum() != 0) {
      if (k.testBit(0)) result = add(result, addend);
      addend = add(addend, addend);
      k = k.shiftRight(1);
    }
    return result;
  }

  private static Point add(Point a, Point b) {
    if (a.infinity) return b;
    if (b.infinity) return a;
    if (a.x.equals(b.x) && a.y.add(b.y).mod(P).signum() == 0) return new Point(BigInteger.ZERO, BigInteger.ZERO, true);
    BigInteger slope = a.x.equals(b.x)
        ? a.x.multiply(a.x).multiply(BigInteger.valueOf(3)).multiply(a.y.shiftLeft(1).modInverse(P)).mod(P)
        : b.y.subtract(a.y).multiply(b.x.subtract(a.x).mod(P).modInverse(P)).mod(P);
    BigInteger x = slope.multiply(slope).subtract(a.x).subtract(b.x).mod(P);
    BigInteger y = slope.multiply(a.x.subtract(x)).subtract(a.y).mod(P);
    return new Point(x, y, false);
  }

  private static byte[] sha256(byte[] input) throws Exception { return MessageDigest.getInstance("SHA-256").digest(input); }
  private static byte[] fixed(BigInteger n) {
    byte[] raw = n.toByteArray(); byte[] out = new byte[32];
    int src = raw.length == 33 && raw[0] == 0 ? 1 : 0;
    System.arraycopy(raw, src, out, 32 - (raw.length - src), raw.length - src); return out;
  }
  private static byte[] concat(byte[]... parts) {
    int len = 0; for (byte[] p : parts) len += p.length; byte[] out = new byte[len]; int at = 0;
    for (byte[] p : parts) { System.arraycopy(p, 0, out, at, p.length); at += p.length; } return out;
  }
  private static String hex(byte[] value) { StringBuilder b = new StringBuilder(); for (byte v : value) b.append(String.format("%02x", v)); return b.toString(); }
  private static String quote(String value) { return value.replace("\\", "\\\\").replace("\"", "\\\""); }
  private static int javaMajor(String value) { return Integer.parseInt(value.startsWith("1.") ? value.substring(2) : value.split("\\.")[0]); }
  private static void die(String message) { System.err.println("JavaOracleHarness: error: " + message); System.exit(2); }
}
