class CarStatsRunner {
 public static void main(String[] args) {
  CarDefine c=new CarDefine();
  for(int i=0;i<16;i++) {
   print(c,i);
  }
 }
 static void print(CarDefine c,int i) {
   System.out.print(i);
   for(int v:c.swits[i]) System.out.print(","+v);
   for(float v:c.acelf[i]) System.out.printf(",%08x",Float.floatToRawIntBits(v));
   System.out.printf(",%d,%08x,%d,%d,%08x,%08x,%d,%d,%08x,%d,%d,%d,%08x,%08x,%d,%d,%d,%d%n",
    c.handb[i],Float.floatToRawIntBits(c.airs[i]),c.airc[i],c.turn[i],
    Float.floatToRawIntBits(c.grip[i]),Float.floatToRawIntBits(c.bounce[i]),c.flipy[i],
    c.powerloss[i],Float.floatToRawIntBits(c.dammult[i]),c.clrad[i],c.msquash[i],
    c.maxmag[i],Float.floatToRawIntBits(c.moment[i]),Float.floatToRawIntBits(c.comprad[i]),
    c.push[i],c.revpush[i],c.lift[i],c.revlift[i]);
 }
}
