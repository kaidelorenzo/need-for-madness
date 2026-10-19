// One update from independent initial states. Mad.drive itself is extracted
// unchanged from the pinned source, including its integer narrowing.
class BranchRunner {
 public static void main(String[] args) {
  if(args.length>0&&args[0].equals("distance")) {
   Mad mad=new Mad(new CarDefine(),new Medium(),new Record(),new xtGraphics(),0);
   for(float[] values:new float[][]{
    {0,0.5f,0,0.5f,0,0.5f},{0,1.5f,0,1.5f,0,1.5f},
    {0,100000,0,100000,0,100000},{Float.NaN,0,0,0,0,0},
    {123.5f,-5.5f,8.25f,1.25f,-9.5f,3.25f}}) {
    for(float value:values)System.out.printf("%08x,",Float.floatToRawIntBits(value));
    System.out.println(mad.rpy(values[0],values[1],values[2],values[3],values[4],values[5]));
   }
   return;
  }
  for(int scenario=0;scenario<6;scenario++) {
   Medium m=new Medium();Mad mad=new Mad(new CarDefine(),m,new Record(),new xtGraphics(),0);
   mad.power=98;ContO body=new ContO();body.m=m;body.y=-1000;
   Trackers t=new Trackers();t.sect=new int[1][1][0];Control c=new Control();
   if(scenario==0) { mad.scy=new float[]{0,0,20,20}; }
   if(scenario==1) { mad.scy=new float[]{0,20,0,20}; }
   if(scenario==2) { mad.cn=8;mad.speed=100;mad.mtouch=true;body.xz=45; }
   if(scenario==3) {
    body.y=0;java.util.Arrays.fill(mad.scy,80);java.util.Arrays.fill(mad.scz,200);
    t.sect=new int[][][]{{{0}}};t.nt=1;t.x[0]=0;t.y[0]=100;t.z[0]=0;
    t.radx[0]=1000;t.rady[0]=1000;t.radz[0]=1000;
   }
   if(scenario==4) { mad.pushed=true;c.handb=true;c.up=true; }
   if(scenario==5) { body.y=200;mad.pzy=45;mad.cntouch=10; }
   mad.drive(c,body,t,new CheckPoints());
   System.out.printf("%d,%d,%d,%d,%d,%d,%d,%d,%d,%d",scenario,body.x,body.y,body.z,
    mad.pxy,mad.pzy,mad.loop,mad.cntouch,mad.mtouch?1:0,mad.wtouch?1:0);
   for(float[] velocities:new float[][]{mad.scx,mad.scy,mad.scz})
    for(float value:velocities)System.out.printf(",%08x",Float.floatToRawIntBits(value));
   System.out.printf(",%08x%n",Float.floatToRawIntBits(m.random()));
  }
 }
}
