// Independent bytecode probe; provenance and gain derivation: assets/music/README.md.
// Exercise the real mono mixer with constant source samples, not a Rust-derived formula.
package ds.nfm.mod;
import ds.nfm.ModuleLoader;
import java.io.*;
import java.nio.file.*;
import java.util.zip.*;
public class AudioGainOracle {
  public static void main(String[] args) throws Exception {
    byte[] digest = java.security.MessageDigest.getInstance("SHA-256").digest(Files.readAllBytes(Paths.get(args[1])));
    StringBuilder hash = new StringBuilder();
    for (byte value : digest) hash.append(String.format("%02x", value & 255));
    if (!hash.toString().equals("7c6229855c8bfa72ac24f947feeda682128ab4f13a2f6f13296bcfe29a6cc2c2"))
      throw new IllegalArgumentException("Unexpected audio reference jar: " + hash);
    ByteArrayOutputStream bytes = new ByteArrayOutputStream();
    try (ZipOutputStream zip = new ZipOutputStream(bytes)) {
      zip.putNextEntry(new ZipEntry("sample.mod"));
      zip.write(Files.readAllBytes(Paths.get(args[0])));
      zip.closeEntry();
    }
    Mod module = (Mod)ModuleLoader.loadMod(new ZipInputStream(new ByteArrayInputStream(bytes.toByteArray())));
    System.out.println("mode,raw_gain,effective_gain,volume,channels,sample");
    int[] gains = {240,190,170,205,170,370,205,230,180,280,120,260,270,190,162,220,300,200,200,232,370,290,222,230,220,261,276,182,220,200,350,310,160,500,200,200,135,345};
    for(int n = 0; n < gains.length; n++) {
      int effective = n >= 32 ? gains[n] : (int)(gains[n] * 0.8f);
      for(int volume : new int[]{32,64}) for(int channels : new int[]{1,4}) {
        ModSlayer slayer = new ModSlayer(module, 44100, effective, 125);
        slayer.bit16 = true;
        slayer.startplaying(false);
        int[] buffer = new int[8];
        for(int channel=0; channel<channels; channel++) {
          ModTrackInfo track = new ModTrackInfo();
          track.samples = new byte[8];
          java.util.Arrays.fill(track.samples, (byte)64);
          track.volume = volume;
          track.length = 8;
          track.pitch = 4096;
          slayer.mixtrack_16_mono(track, buffer, 0, 8);
        }
        System.out.println((n == 32 ? "interface" : n == 33 ? "cars" : n == 34 ? "stages" : n == 35 ? "nfm2-cars" : n == 36 ? "nfm2-stages" : n == 37 ? "nfm2-menu" : "stage"+(n+1))+","+gains[n]+","+effective+","+volume+","+channels+","+buffer[3]);
      }
    }
  }
}
