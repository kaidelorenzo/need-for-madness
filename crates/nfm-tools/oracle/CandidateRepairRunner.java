// Characterize proposed repairs using original Mad.drive, not replacement rules.
// A reproduced source behavior is not automatically a defect; Rust tests name
// the observed contract and the evidence audit records that distinction.
class CandidateRepairRunner {
 static final String[] CASES={"skin","departure","support","stale","weak_zero","weak_small","weak_medium","handoff","rest_follow","wrap_follow","snap_follow"};
 static ContO initialize(Mad mad,String name) {
  ContO body=new ContO();body.m=mad.m;body.x=body.z=0;mad.power=98;
  float distance=0;
  for(int k=0;k<4;k++)distance+=(float)Math.sqrt(body.keyz[k]*body.keyz[k]+body.keyx[k]*body.keyx[k]);
  mad.forca=distance/10000.0f*(float)(mad.cd.bounce[0]-0.3);
  switch(name) {
   case "skin": java.util.Arrays.fill(mad.scy,-11);break;
   case "departure":
    java.util.Arrays.fill(mad.scy,-40);mad.mtouch=mad.wtouch=mad.gtouch=true;break;
   case "support":
    body.y=300;body.xy=mad.pxy=20;mad.mtouch=mad.wtouch=true;break;
   case "stale": body.y=300;java.util.Arrays.fill(mad.scy,20);break;
   case "weak_zero": case "weak_small": case "weak_medium":
    body.y=-10000;
    mad.scy[1]=mad.scy[3]=name.equals("weak_small")?0.001f:name.equals("weak_medium")?0.1f:0;
    break;
   case "handoff":
    mad.mtouch=mad.wtouch=mad.gtouch=true;mad.speed=230;mad.skid=2;
    java.util.Arrays.fill(mad.scz,200);break;
   case "rest_follow":
    body.y=-1051;mad.pzy=30;body.zy=20;mad.mtouch=mad.wtouch=true;break;
   case "wrap_follow": body.y=-10000;body.zy=360;break;
   case "snap_follow": body.y=300;mad.pxy=5;body.xy=89;java.util.Arrays.fill(mad.scy,20);break;
   default: throw new IllegalArgumentException(name);
  }
  return body;
 }
 static Trackers trackers(String name) {
  Trackers t=LandingMatrixRunner.trackers(0);
  if(name.equals("stale")||name.equals("rest_follow")) {
   t.nt=1;t.sect=new int[][][]{{{0}}};
   t.x[0]=t.z[0]=0;t.radx[0]=t.radz[0]=2000;t.rady[0]=1000;t.dam[0]=1;
   if(name.equals("stale")){t.y[0]=240;t.xy[0]=10;}
   else {t.y[0]=-1000;t.zy[0]=-30;}
  }
  return t;
 }
 static Control control(String name) {Control c=new Control();c.up=name.equals("handoff");return c;}
 static void state(String name,int tick,Mad mad,ContO body) {
  StringBuilder row=new StringBuilder(name+","+tick);
  for(float v:new float[]{body.x,body.y,body.z,body.xz,body.xy,body.zy,body.wxz,mad.pxy,mad.pzy,mad.speed})row.append(',').append(v);
  row.append(',').append(mad.mtouch?1:0).append(',').append(mad.wtouch?1:0).append(',').append(mad.skid).append(',').append(mad.cntouch);
  for(float[] axis:new float[][]{mad.scx,mad.scy,mad.scz})for(float v:axis)row.append(',').append(v);
  System.out.println(row);
 }
 static void equivalent(Mad a,ContO c,Mad b,ContO d) {
  if(c.x!=d.x||c.y!=d.y||c.z!=d.z||c.xz!=d.xz||c.xy!=d.xy||c.zy!=d.zy||c.wxz!=d.wxz||a.pxy!=b.pxy||a.pzy!=b.pzy||a.speed!=b.speed||a.mtouch!=b.mtouch||a.wtouch!=b.wtouch||a.skid!=b.skid||a.cntouch!=b.cntouch||a.hitmag!=b.hitmag||!java.util.Arrays.equals(a.scx,b.scx)||!java.util.Arrays.equals(a.scy,b.scy)||!java.util.Arrays.equals(a.scz,b.scz))
   throw new AssertionError("observations changed source movement");
 }
 public static void main(String[] args) {
  boolean states=args[0].equals("states");
  if(states)System.out.println("case,tick,x,y,z,heading,visual_roll,visual_pitch,steering,roll,pitch,speed,full,contact,skid,partial_clock,vx0,vx1,vx2,vx3,vy0,vy1,vy2,vy3,vz0,vz1,vz2,vz3");
  else System.out.println("tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact");
  for(String name:states?CASES:new String[]{args[0]}) {
   CarDefine cd=new CarDefine();
   Mad mad=states?new Mad(cd,new Medium(),new Record(),new xtGraphics(),0):new TracedMad(cd,new Medium());
   Mad plain=new Mad(cd,new Medium(),new Record(),new xtGraphics(),0);
   ContO body=initialize(mad,name),other=initialize(plain,name);
   for(int tick=1;tick<=8;tick++) {
    mad.power=plain.power=98;LandingStepRunner.tick=tick;
    if(!states)LandingStepRunner.sample("entry",mad,body,null);
    mad.drive(control(name),body,trackers(name),new CheckPoints());
    plain.drive(control(name),other,trackers(name),new CheckPoints());
    equivalent(mad,body,plain,other);
    if(states)state(name,tick,mad,body);else LandingStepRunner.sample("final",mad,body,null);
   }
  }
 }
}
