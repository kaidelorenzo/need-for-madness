// Geometry-only adapter. Numeric conversion/scaling blocks are extracted from ContO.java.
class ModelRunner {
 int[] keyx=new int[4],keyz=new int[4];int maxR=0;
 @@GETVALUE@@
 void run(String path) throws Exception {
  int n3=0,n6=0,n8=0,ground=0;
  float n4=1.0f,n5=1.0f;
  float[] array3={1.0f,1.0f,1.0f};
  int[] array4=new int[100],array5=new int[100],array6=new int[100],array7={0,0,0};
  for(String raw:java.nio.file.Files.readAllLines(java.nio.file.Path.of(path))) {
   String string=raw.trim();
   if(string.startsWith("<p>")) n3=0;
   @@COLOR@@
   @@VERTEX@@
   if(string.startsWith("</p>")) {
    System.out.printf("p,%d,%d,%d,%d",array7[0],array7[1],array7[2],n8);
    for(int i=0;i<n3;i++)System.out.printf(",%d,%d,%d",array4[i],array5[i],array6[i]);
    System.out.println();
   }
   @@WHEEL@@
   @@SCALE@@
  }
  System.out.print("g");
  for(int value:keyx)System.out.print(","+value);
  for(int value:keyz)System.out.print(","+value);
  System.out.printf(",%d,%d%n",ground,maxR);
 }
 public static void main(String[] args) throws Exception { new ModelRunner().run(args[0]); }
}
