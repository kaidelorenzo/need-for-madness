// Full source Mad.drive updates, not a reimplementation of the wall formulas.
// Scenarios: mixed wheel motion, separating overlap, open back, drive pressure,
// and a genuine slow impact. Columns are mirrored by the Rust source test.
class WallMotionRunner {
 public static void main(String[] args) {
  for(int scenario=0;scenario<6;scenario++)for(int normal=0;normal<4;normal++)for(int radius:new int[]{100,287,600}) {
   if(scenario==3&&(normal!=0||radius!=600))continue;
   Medium m=new Medium();Mad mad=new Mad(new CarDefine(),m,new Record(),new xtGraphics(),0);
   ContO body=new ContO();body.m=m;body.x=0;body.z=0;
   mad.forca=((float)Math.sqrt(body.keyz[0]*body.keyz[0]+body.keyx[0]*body.keyx[0])+(float)Math.sqrt(body.keyz[1]*body.keyz[1]+body.keyx[1]*body.keyx[1])+(float)Math.sqrt(body.keyz[2]*body.keyz[2]+body.keyx[2]*body.keyx[2])+(float)Math.sqrt(body.keyz[3]*body.keyz[3]+body.keyx[3]*body.keyx[3]))/10000.0f*(float)(mad.cd.bounce[0]-0.3);
   boolean zaxis=normal<2;int sign=normal%2==0?1:-1;
   int[] keys=zaxis?body.keyz:body.keyx;int extent=Integer.MIN_VALUE;
   for(int key:keys)extent=Math.max(extent,sign*key);
   int center=sign*(-extent-1);
   if(scenario==1)center=sign*(-extent+20);
   if(scenario==2)center=sign*200;
   if(scenario==3)center=-extent;
   if(zaxis)body.z=center;else body.x=center;
   for(int k=0;k<4;k++) {
    float speed=sign*(scenario==0?(sign*keys[k]==extent?-10:100):scenario==1||scenario==2?-10:scenario==4?0.5f:scenario==5?100:0);
    if(zaxis)mad.scz[k]=speed;else mad.scx[k]=speed;
   }
   if(scenario==3){mad.mtouch=true;mad.wtouch=true;}
   Trackers t=new Trackers();t.nt=1;t.sect=new int[][][]{{{0}}};
   t.x[0]=zaxis?0:sign*radius;t.z[0]=zaxis?sign*radius:0;t.y[0]=-5000;
   t.radx[0]=zaxis?10000:radius;t.radz[0]=zaxis?radius:10000;t.rady[0]=7100;
   t.xy[0]=zaxis?0:sign*90;t.zy[0]=zaxis?sign*90:0;t.dam[0]=1;
   Control c=new Control();if(scenario==3){c.up=true;c.left=true;}
   for(int tick=0;tick<(scenario==3?64:3);tick++) {
    mad.power=98;mad.drive(c,body,t,new CheckPoints());
    System.out.printf("%d,%d,%d,%d",scenario,normal,radius,tick);
    for(int v:new int[]{body.x,body.y,body.z,body.xz,body.xy,body.zy,body.wxz,mad.pxy,mad.pzy})System.out.printf(",%d",v);
    for(float[] vs:new float[][]{mad.scx,mad.scy,mad.scz})for(float v:vs)System.out.printf(",%08x",Float.floatToRawIntBits(v));
    System.out.printf(",%08x,%d,%d,%d,%d,%08x%n",Float.floatToRawIntBits(mad.speed),mad.hitmag,mad.skid,mad.mtouch?1:0,mad.wtouch?1:0,Float.floatToRawIntBits(m.random()));
   }
  }
 }
}
