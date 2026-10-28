// Controlled landings using unmodified Mad.drive, original handling records and
// wheel anchors decoded by the extracted ContO/Wheels geometry adapter.
// Deformable panels are omitted, matching the Rust source-control comparison.
class LandingMatrixRunner {
 static final int[] CARS={0,3,4,13};
 static final String[] NAMES={"2000tornados","lescrab","nimi","masheen"};
 static final int[][] POSES={{0,0},{0,15},{0,45},{0,-45},{0,90},{45,0},{-45,0},{25,40},{0,180},{90,0}}; // pitch, roll
 static final double HZ=1100.0/53.0;
 static class Plane {
  double y,angle,radx=Double.POSITIVE_INFINITY,radz=Double.POSITIVE_INFINITY,rady=Double.POSITIVE_INFINITY;
  Plane(int surface){y=surface>=3?-300:250;angle=surface==3?-15:0;rady=surface==3?10000:surface==4?200:surface==0?Double.POSITIVE_INFINITY:0;if(surface==4){radx=600;radz=20000;}}
  double clearance(double[] p){double a=Math.toRadians(angle);return (y-p[1])*Math.cos(a)+p[2]*Math.sin(a);}
  boolean contains(double[] p){return Math.abs(p[0])<radx&&Math.abs(p[2])<radz;}
 }
 static class Sample {
  double[] physical=new double[2],visual=new double[2],vy=new double[4];double[][] points=new double[4][3];boolean contact,full;double up;
  Sample(Mad mad,ContO body){
   physical[0]=mad.pxy;physical[1]=mad.pzy;visual[0]=body.xy;visual[1]=body.zy;contact=mad.wtouch;full=mad.mtouch;
   double r=Math.toRadians(mad.pxy),p=Math.toRadians(mad.pzy),h=Math.toRadians(body.xz);
   int offset=mad.capsized?mad.cd.flipy[mad.cn]+mad.squash:body.grat;
   up=Math.cos(r)*Math.cos(p);
   for(int k=0;k<4;k++){
    vy[k]=mad.scy[k];double x=body.keyx[k]*Math.cos(r)-offset*Math.sin(r),y=body.keyx[k]*Math.sin(r)+offset*Math.cos(r);
    double z=y*Math.sin(p)+body.keyz[k]*Math.cos(p);y=y*Math.cos(p)-body.keyz[k]*Math.sin(p);
    points[k]=new double[]{body.x+x*Math.cos(h)-z*Math.sin(h),body.y+y,body.z+x*Math.sin(h)+z*Math.cos(h)};
   }
  }
  int mask(){int n=0;for(int i=0;i<4;i++)if(vy[i]<0)n|=1<<i;return n;}
  boolean finite(){for(double v:vy)if(!Double.isFinite(v))return false;return true;}
 }
 static class Metrics {
  int first=-1,firstMask=0,seen=0,recovery=-1,runs=0,stable=0;boolean departed=false,returned=false,exited=false,finite=true,finalContact=false;
  double[] firstPose={0,0},allPose=null,travel={0,0},visualTravel={0,0},maxStep={0,0};
  double incoming=0,upward=0,clearance=0,penetration=0,finalUp=0;
  void observe(Sample before,Sample after,int tick,Plane plane){
   finite&=after.finite();if(!finite)return;finalUp=after.up;finalContact=after.contact;
   if(after.contact&&!before.contact)runs++;
   for(double[] p:after.points){double c=250-p[1];if(plane.contains(p)&&Math.abs(p[1]-plane.y)<plane.rady)c=Math.min(c,plane.clearance(p));penetration=Math.max(penetration,-c);}
   for(int a=0;a<2;a++)maxStep[a]=Math.max(maxStep[a],Math.abs(delta(before.physical[a],after.physical[a])));
   if(first<0&&after.contact){first=tick;firstPose=before.physical.clone();firstMask=after.mask();incoming=sum(before.vy)/4+7;}
   if(first<0)return;
   for(double[] p:after.points)exited|=!plane.contains(p);
   if(after.up>0.95&&after.full)stable++;else stable=0;
   if(recovery<0&&stable>=Math.ceil(HZ/4))recovery=tick-first;
   if(returned)return;
   for(int a=0;a<2;a++){travel[a]+=Math.abs(delta(before.physical[a],after.physical[a]));visualTravel[a]+=Math.abs(delta(before.visual[a],after.visual[a]));}
   double c=Double.POSITIVE_INFINITY;for(double[] p:after.points)c=Math.min(c,plane.clearance(p));clearance=Math.max(clearance,c);
   boolean allBefore=seen==15;seen|=after.mask();if(!allBefore&&seen==15){allPose=before.physical.clone();upward=-sum(after.vy)/4;}
   if(departed&&after.contact)returned=true;departed|=seen==15&&!after.contact;
  }
  String fields(){return String.join(",",opt(first),num(firstPose[0]),num(firstPose[1]),""+firstMask,num(incoming),
   allPose==null?"":num(allPose[0]),allPose==null?"":num(allPose[1]),num(upward),num(clearance),num(travel[0]),num(travel[1]),
   num(visualTravel[0]),num(visualTravel[1]),bit(departed),bit(returned),num(penetration),opt(recovery),""+runs,num(finalUp),bit(finalContact),
   num(maxStep[0]),num(maxStep[1]),bit(exited),bit(finite));}
 }
 static double delta(double a,double b){double d=(b-a+180)%360;if(d<0)d+=360;return d-180;}
 static double sum(double[] a){double n=0;for(double v:a)n+=v;return n;}
 static String num(double v){return String.format(java.util.Locale.ROOT,"%.6f",v);}
 static String bit(boolean v){return v?"1":"0";}
 static String opt(int v){return v<0?"":""+v;}
 static Trackers trackers(int surface){
  Trackers t=new Trackers();t.sect=new int[1][1][0];
  if(surface!=0){t.nt=1;t.sect=new int[][][]{{{0}}};t.y[0]=surface>=3?-300:250;t.radx[0]=surface==4?600:20000;t.radz[0]=20000;
   t.rady[0]=surface==3?10000:surface==4?200:0;t.zy[0]=surface==3?-15:0;t.skd[0]=surface==1?3:surface==2?4:0;}
  return t;
 }
 public static void main(String[] args)throws Exception{
  System.out.println("car,pose,descent,gap,surface,forward,initial_y,first_step,first_roll,first_pitch,first_outgoing_mask,incoming_vertical,all_up_roll,all_up_pitch,mean_upward,clearance_cm,roll_travel,pitch_travel,visual_roll_travel,visual_pitch_travel,departed,returned,penetration_cm,recovery_step,contact_runs,final_up,final_contact,max_roll_step,max_pitch_step,surface_exit,finite");
  CarDefine cd=new CarDefine();
  for(int c=0;c<CARS.length;c++){
   ModelRunner model=new ModelRunner();try(java.io.PrintStream sink=new java.io.PrintStream(java.io.OutputStream.nullOutputStream())){model.output=sink;model.run(java.nio.file.Path.of(args[0],NAMES[c]+".rad").toString());}
   for(int pose=0;pose<POSES.length;pose++)for(int descent:new int[]{10,80,220})for(int gap:new int[]{35,55,75})for(int surface=0;surface<5;surface++)for(int forward:surface==0?new int[]{0,120}:new int[]{120}){
    Medium m=new Medium();Mad mad=new Mad(cd,m,new Record(),new xtGraphics(),0);mad.cn=CARS[c];mad.power=98;mad.speed=forward;
    ContO body=new ContO();body.m=m;body.x=surface==4?590:0;body.y=0;body.z=0;body.grat=model.ground;body.maxR=model.maxR;
    body.keyx=model.keyx.clone();body.keyz=model.keyz.clone();body.zy=mad.pzy=POSES[pose][0];body.xy=mad.pxy=POSES[pose][1];
    mad.capsized=Math.cos(Math.toRadians(mad.pxy))*Math.cos(Math.toRadians(mad.pzy))<0;
    java.util.Arrays.fill(mad.scy,descent);java.util.Arrays.fill(mad.scz,forward);
    float distance=0;for(int k=0;k<4;k++)distance+=(float)Math.sqrt(body.keyz[k]*body.keyz[k]+body.keyx[k]*body.keyx[k]);
    mad.forca=distance/10000.0f*(float)(cd.bounce[mad.cn]-0.3);
    Plane plane=new Plane(surface);Sample atZero=new Sample(mad,body);double clearance=Double.POSITIVE_INFINITY;
    for(double[] p:atZero.points)clearance=Math.min(clearance,plane.clearance(p));
    body.y=(int)Math.floor((clearance-gap)/Math.cos(Math.toRadians(plane.angle)));int initialY=body.y;
    Trackers t=trackers(surface);Metrics metrics=new Metrics();
    for(int tick=1;tick<=Math.ceil(HZ*3);tick++){
     Sample before=new Sample(mad,body);mad.power=98;Control control=new Control();CheckPoints checkpoints=new CheckPoints();mad.drive(control,body,t,checkpoints);mad.sourceStunts(control,body,checkpoints);Sample after=new Sample(mad,body);
     metrics.observe(before,after,tick,plane);if(!metrics.finite)break;
    }
    System.out.println(CARS[c]+","+pose+","+descent+","+gap+","+surface+","+forward+","+initialY+","+metrics.fields());
   }
  }
 }
}
