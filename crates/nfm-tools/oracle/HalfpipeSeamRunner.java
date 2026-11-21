// Ghosts and Magic places two halfpipe.rad objects 1960 cm apart. These are
// the eight original trackers after div(7) scaling, translated to each object.
// Only the inner wall pair is omitted in the control; Mad.drive is unchanged.
class HalfpipeSeamRunner {
 public static void main(String[] args) {
  boolean along=args.length>0 && args[0].equals("along");
  int[][] shape={{0,-297,210,0,90,980,490,210},{0,-555,700,0,0,980,210,490},
   {0,24,-169,0,-32,980,175,315},{0,169,-529,0,-14,980,140,315},
   {0,234,-914,0,-5,980,140,280},{0,187,1085,0,-90,980,70,140},
   {-875,187,235,90,0,140,70,954},{875,187,235,-90,0,140,70,954}};
  for(int control=0;control<2;control++) {
   Trackers t=new Trackers();
   for(int object=0;object<2;object++)for(int index=0;index<8;index++) {
    if(control==1&&((object==0&&index==7)||(object==1&&index==6)))continue;
    int[] v=shape[index];int i=t.nt++;
    t.x[i]=v[0]+1960*object;t.y[i]=v[1];t.z[i]=v[2];
    t.xy[i]=v[3];t.zy[i]=v[4];t.radx[i]=v[5];t.rady[i]=v[6];t.radz[i]=v[7];t.dam[i]=1;t.skd[i]=1;
   }
   t.sect=new int[1][1][t.nt];for(int i=0;i<t.nt;i++)t.sect[0][0][i]=i;
   Medium medium=new Medium();Mad mad=new Mad(new CarDefine(),medium,new Record(),new xtGraphics(),0);
   ContO body=new ContO();body.m=medium;body.x=0;body.y=166;body.z=-700;body.xz=-90;
   mad.speed=120;
   if(along){body.x=980;body.xz=0;java.util.Arrays.fill(mad.scz,120);}
   else java.util.Arrays.fill(mad.scx,120);
   Control input=new Control();input.up=true;
   for(int tick=0;tick<(along?42:24);tick++) {
    mad.power=98;mad.drive(input,body,t,new CheckPoints());
    System.out.printf("%d,%d,%d,%d,%d,%.6f,%d,%d%n",control,tick,body.x,body.y,body.z,mad.speed,mad.hitmag,input.wall);
   }
  }
 }
}
